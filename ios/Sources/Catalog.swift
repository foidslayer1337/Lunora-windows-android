import Foundation

typealias Object = [String: Any]
struct Song: Codable, Identifiable, Hashable {
    let id: String
    var title: String
    var artist: String
    var seconds: Double
    var art: URL?
    var genre = ""
    var tags = ""
    var bpm: Double = 0
    var waveform: URL?
    var file: String?
    var localURL: URL? { file.map { Library.audio.appendingPathComponent($0) } }
}

struct Pending: Codable, Identifiable {
    var id: String
    var title: String
    var artist: String
}

enum Issue: String, LocalizedError {
    case unavailable = "Brak dostępnego strumienia. Spróbuj innego wyniku."
    case catalog = "Katalog SoundCloud chwilowo nie odpowiada."
    case spotify = "Nie udało się odczytać publicznego podglądu Spotify."
    case audio = "Nie można odtworzyć tego pliku."
    var errorDescription: String? { rawValue }
}

extension String {
    func captures(_ pattern: String) -> [String] {
        guard let re = try? NSRegularExpression(pattern: pattern) else { return [] }
        return re.matches(in:self, range:NSRange(startIndex...,in:self)).compactMap { m in
            guard let r = Range(m.range(at:1),in:self) else { return nil }
            return String(self[r])
        }
    }
    func spotify(_ type: String) -> String? {
        captures("^(?:https://open\\.spotify\\.com/(?:intl-[a-z]+/)?(?:embed/)?\(type)/|spotify:\(type):)([a-zA-Z0-9]{22})/?(?:[?#].*)?$").first
    }
    var tokens: Set<String> {
        Set(folding(options:[.diacriticInsensitive,.caseInsensitive],locale:.current)
            .lowercased().components(separatedBy:CharacterSet.alphanumerics.inverted).filter { !$0.isEmpty })
    }
}

enum HTTP {
    static func get(_ url: URL, max: Int = 4_000_000) async throws -> Data {
        guard url.scheme == "https" else { throw Issue.unavailable }
        var req = URLRequest(url:url,timeoutInterval:14)
        req.setValue("Mozilla/5.0", forHTTPHeaderField:"User-Agent")
        let (data, response) = try await URLSession.shared.data(for:req)
        try Task.checkCancellation()
        guard let status = (response as? HTTPURLResponse)?.statusCode, (200...299).contains(status),
              data.count <= max else { throw Issue.catalog }
        return data
    }
    static func json(_ data: Data) throws -> Object {
        guard let obj = try JSONSerialization.jsonObject(with:data) as? Object else { throw Issue.catalog }
        return obj
    }
}

actor Catalog {
    static let shared = Catalog()
    private var bootstrap: Task<String,Error>?
    private var streams: [String:(Date,URL)] = [:]
    private var inflight: [String:Task<URL,Error>] = [:]
    private var feedCache: (Set<String>,Date,[Song])?
    private let api = "https://api-v2.soundcloud.com/"

    // Reuse the public website's catalog identifier. Never store account tokens.
    private func client() async throws -> String {
        if let saved = UserDefaults.standard.string(forKey:"catalogID") { return saved }
        if let task = bootstrap { return try await task.value }
        let task = Task<String,Error> {
            let html = String(decoding:try await HTTP.get(URL(string:"https://soundcloud.com/")!),as:UTF8.self)
            let sources = html.captures(#"<script[^>]+src="(https://[^"]+\.sndcdn\.com/[^"]+)""#)
            for src in sources.reversed().prefix(24) {
                try Task.checkCancellation()
                guard let url = URL(string:src), url.host?.hasSuffix(".sndcdn.com") == true,
                      let js = try? await HTTP.get(url, max:8_000_000) else { continue }
                if let id = String(decoding:js,as:UTF8.self).captures(#"client_id\s*:\s*"([a-zA-Z0-9]{32})""#).first {
                    UserDefaults.standard.set(id,forKey:"catalogID")
                    return id
                }
            }
            throw Issue.catalog
        }
        bootstrap = task
        defer { bootstrap = nil }
        return try await task.value
    }

    private func call(_ address: String, _ params: [String:String] = [:], retry: Bool = true) async throws -> Object {
        guard var url = URLComponents(string:address), url.host == "api-v2.soundcloud.com", url.scheme == "https" else { throw Issue.catalog }
        let key = try await client()
        url.queryItems = (url.queryItems ?? []) + params.map { URLQueryItem(name:$0.key,value:$0.value) } + [URLQueryItem(name:"client_id",value:key)]
        guard let endpoint = url.url else { throw Issue.catalog }
        do { return try HTTP.json(await HTTP.get(endpoint)) }
        catch Issue.catalog where retry && (address.hasSuffix("/search/tracks") || address.hasPrefix(api+"tracks/")) {
            UserDefaults.standard.removeObject(forKey:"catalogID")
            return try await call(address,params,retry:false)
        }
    }

    private func song(_ item: Object) -> Song? {
        guard let number = item["id"] as? NSNumber, let title = item["title"] as? String,
              item["policy"] as? String != "BLOCK", item["streamable"] as? Bool != false else { return nil }
        let publisher = item["publisher_metadata"] as? Object
        let user = item["user"] as? Object
        let artist = publisher?["artist"] as? String ?? user?["username"] as? String ?? "SoundCloud"
        let art = (item["artwork_url"] as? String ?? user?["avatar_url"] as? String)?
            .replacingOccurrences(of:"-large.",with:"-t300x300.")
        let tempo = item["bpm"] ?? publisher?["bpm"]
        return Song(id:number.stringValue,title:title,artist:artist,
                    seconds:(item["duration"] as? NSNumber)?.doubleValue ?? 0,
                    art:art.flatMap(URL.init(string:)),genre:item["genre"] as? String ?? "",
                    tags:item["tag_list"] as? String ?? "",bpm:(tempo as? NSNumber)?.doubleValue ?? 0,
                    waveform:(item["waveform_url"] as? String).flatMap(URL.init(string:)))
    }

    private func rows(_ obj: Object) -> [Song] {
        (obj["collection"] as? [Object] ?? []).compactMap { row in
            guard var s = song(row) else { return nil }
            s.seconds /= 1000
            return s
        }
    }

    func search(_ text: String) async throws -> [Song] {
        var query = text
        if let id = text.spotify("track") {
            let url = URL(string:"https://open.spotify.com/oembed?url=https://open.spotify.com/track/"+id)!
            guard let name = try HTTP.json(await HTTP.get(url))["title"] as? String else { throw Issue.spotify }
            query = name
        }
        return try await rows(call(api+"search/tracks",["q":query,"limit":"18"]))
    }

    func stream(_ id: String, refresh: Bool = false) async throws -> URL {
        if !refresh, let cached = streams[id], cached.0 > Date() { return cached.1 }
        if let task = inflight[id] { return try await task.value }
        let task = Task<URL,Error> {
            let info = try await call(api+"tracks/"+id)
            guard !["BLOCK","SNIP"].contains(info["policy"] as? String ?? ""), info["streamable"] as? Bool != false,
                  let media = info["media"] as? Object, let list = media["transcodings"] as? [Object] else { throw Issue.unavailable }
            for preset in ["aac_96k","aac_160k","mp3_0_1"] {
                for row in list where row["preset"] as? String == preset && row["snipped"] as? Bool != true {
                    guard let format = row["format"] as? Object, format["protocol"] as? String == "hls",
                          let addr = row["url"] as? String, let data = try? await call(addr),
                          let link = data["url"] as? String, let url = URL(string:link), url.scheme == "https" else { continue }
                    return url
                }
            }
            throw Issue.unavailable
        }
        inflight[id] = task
        defer { inflight.removeValue(forKey:id) }
        let url = try await task.value
        streams = streams.filter { $0.value.0 > Date() }
        streams[id] = (Date().addingTimeInterval(220),url)
        return url
    }

    func playlist(_ id: String) async throws -> (String,[Pending]) {
        let html = String(decoding:try await HTTP.get(URL(string:"https://open.spotify.com/embed/playlist/"+id)!),as:UTF8.self)
        guard let json = html.captures(#"(?s)<script[^>]+id="__NEXT_DATA__"[^>]*>(.*?)</script>"#).first else { throw Issue.spotify }
        var obj = try HTTP.json(Data(json.utf8))
        for key in ["props","pageProps","state","data","entity"] {
            guard let next = obj[key] as? Object else { throw Issue.spotify }
            obj = next
        }
        var seen = Set<String>()
        let rows: [Pending] = (obj["trackList"] as? [Object] ?? []).compactMap { row in
            guard let key = (row["uri"] as? String)?.spotify("track"), seen.insert(key).inserted,
                  let title = row["title"] as? String else { return nil }
            return Pending(id:key,title:title,artist:row["subtitle"] as? String ?? "")
        }
        guard !rows.isEmpty else { throw Issue.spotify }
        return (obj["title"] as? String ?? "Spotify",rows)
    }

    static func match(_ item: Pending, _ songs: [Song]) -> Song? {
        let title = item.title.tokens
        let artist = item.artist.components(separatedBy:CharacterSet(charactersIn:",;·")).first?.tokens ?? []
        let versions = "cover remix slowed sped nightcore instrumental live edit".tokens
        guard !artist.isEmpty, !title.isEmpty else { return nil }
        return songs.filter {
            let words = $0.title.tokens
            return title.isSubset(of:words) && artist.isSubset(of:words.union($0.artist.tokens))
                && versions.intersection(title) == versions.intersection(words)
        }.min { $0.title.count < $1.title.count }
    }

    private func dynamics(_ song: Song) async -> [Double]? {
        guard let url = song.waveform, url.host == "wave.sndcdn.com",
              let data = try? await HTTP.get(url,max:20000),
              let obj = try? HTTP.json(data), let values = obj["samples"] as? [Double],
              !values.isEmpty else { return nil }
        let peak = max(1,values.sorted()[Int(Double(values.count)*0.95)])
        let a = values.map { min(1,$0/peak) }
        let n = Double(a.count)
        return [a.reduce(0,+)/n, Double(a.filter { $0 < 0.4 }.count)/n, zip(a,a.dropFirst()).map { abs($0-$1) }.reduce(0,+)/n]
    }

    func discover(_ library: [Song], refresh: Bool) async throws -> [Song] {
        let saved = library.filter { $0.file == nil }
        let ids = Set(saved.map(\.id))
        guard !saved.isEmpty else { return [] }
        if !refresh, let cache = feedCache, cache.0 == ids, cache.1 > Date() { return cache.2 }
        var scores: [(Song,Double)] = []
        var known = ids
        var shapes = [[Double]]()
        for seed in saved.shuffled().prefix(3) {
            try Task.checkCancellation()
            guard let obj = try? await call(api+"tracks/"+seed.id+"/related",["limit":"16","linked_partitioning":"1"]) else { continue }
            if let a = await dynamics(seed) { shapes.append(a) }
            for s in rows(obj) where known.insert(s.id).inserted {
                let genre = seed.genre.tokens.isDisjoint(with:s.genre.tokens) ? 0.0 : 3.0
                let tags = Double(min(3,seed.tags.tokens.intersection(s.tags.tokens).count))
                let tempo = s.bpm > 0 && seed.bpm > 0 ? max(0,2-abs(seed.bpm-s.bpm)/10) : 0
                scores.append((s,genre+tags+tempo))
            }
        }
        scores.sort { $0.1 > $1.1 }
        if !shapes.isEmpty {
            for i in scores.indices.prefix(8) {
                try Task.checkCancellation()
                if let v = await dynamics(scores[i].0) {
                    let distance = shapes.map { shape in zip(shape,v).map { abs($0-$1) }.reduce(0,+) }.min() ?? 1
                    scores[i].1 += max(0,2-distance*3)
                }
            }
        }
        var artists = [String:Int]()
        let result = scores.sorted { $0.1 > $1.1 }.map(\.0).filter {
            artists[$0.artist,default:0] += 1
            return artists[$0.artist,default:0] <= 2
        }
        let list = Array(result.prefix(16))
        if !list.isEmpty { feedCache = (ids,Date().addingTimeInterval(86400),list) }
        return list
    }
}
