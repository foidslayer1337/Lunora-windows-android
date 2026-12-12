import Foundation
import AVFoundation

struct Playlist: Codable, Identifiable {
    var id = UUID()
    var name: String
    var songs = [Song]()
    var shuffle = false
    var source: String?
    var pending = [Pending]()
}

struct Listen: Codable {
    var song: Song
    var seconds = 0.0
}

struct Library: Codable {
    static let directory = FileManager.default.urls(for:.applicationSupportDirectory,in:.userDomainMask)[0]
    static let audio = directory.appendingPathComponent("Music",isDirectory:true)
    static let path = directory.appendingPathComponent("library.json")
    static let bands: [Float] = [60,150,400,1000,2400,15000]
    static let presets: [String:[Float]] = [
        "Neutralny":[0,0,0,0,0,0], "Bas":[7,5,1,0,1,2], "Wokal":[-2,-1,2,4,3,0],
        "Hip-hop":[5,4,-1,1,2,4], "Elektronika":[5,3,-2,0,3,5], "Rock":[4,2,-1,-2,2,4]
    ]
    var lists = [Playlist]()
    var files = [Song]()
    var stats = [String:Listen]()
    var eq = [Float](repeating:0,count:6)
    var enabled = false
    var custom = [String:[Float]]()
    var all: [Song] { lists.flatMap(\.songs) }
    var ranked: [Listen] { stats.values.sorted { $0.seconds > $1.seconds } }

    static func read() throws -> Library {
        if !FileManager.default.fileExists(atPath:path.path) { return Library() }
        return try JSONDecoder().decode(Library.self,from:Data(contentsOf:path))
    }

    func save() throws {
        try FileManager.default.createDirectory(at:Self.directory,withIntermediateDirectories:true)
        try JSONEncoder().encode(self).write(to:Self.path,options:.atomic)
    }

    mutating func add(_ song: Song, to id: UUID) {
        guard let i = lists.firstIndex(where:{ $0.id == id }),
              !lists[i].songs.contains(where:{ $0.id == song.id }) else { return }
        lists[i].songs.append(song)
    }

    static func copy(_ url: URL) throws -> Song {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let id = UUID().uuidString
        let name = id+"."+url.pathExtension
        try FileManager.default.createDirectory(at:audio,withIntermediateDirectories:true)
        let dest = audio.appendingPathComponent(name)
        try FileManager.default.copyItem(at:url,to:dest)
        do {
            let sound = try AVAudioFile(forReading:dest)
            guard sound.length > 0 else { throw Issue.audio }
            let metadata = AVURLAsset(url:dest).commonMetadata
            func info(_ key: AVMetadataKey) -> String? {
                metadata.first { $0.commonKey == key }?.stringValue
            }
            return Song(id:id,title:info(.commonKeyTitle) ?? url.deletingPathExtension().lastPathComponent,
                        artist:info(.commonKeyArtist) ?? "Plik lokalny",
                        seconds:Double(sound.length)/sound.processingFormat.sampleRate,file:name)
        } catch {
            try? FileManager.default.removeItem(at:dest)
            throw error
        }
    }
}
