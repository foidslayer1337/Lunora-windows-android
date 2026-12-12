#if targetEnvironment(simulator) && DEBUG
import AVFoundation
import MediaPlayer

@MainActor
enum Check {
    static var log = ""
    static var once = false
    static let path = FileManager.default.urls(for:.documentDirectory,in:.userDomainMask)[0].appendingPathComponent("verify.txt")
    static func report(_ s: String) {
        log += s+"\n"
        try? log.write(to:path,atomically:true,encoding:.utf8)
    }
    static func expect(_ result: Bool, _ label: String) throws {
        if !result { throw NSError(domain:"Lunora",code:1,userInfo:[NSLocalizedDescriptionKey:label]) }
        report("PASS "+label)
    }
    static func wait(_ test: () -> Bool, _ label: String, _ seconds: Int = 15) async throws {
        for _ in 0..<(seconds*5) {
            if test() { break }
            try await Task.sleep(nanoseconds:200_000_000)
        }
        try expect(test(),label)
    }
    static func tone() throws -> URL {
        let url = FileManager.default.temporaryDirectory.appendingPathComponent("Tone.caf")
        let format = AVAudioFormat(standardFormatWithSampleRate:44100,channels:2)!
        let file = try AVAudioFile(forWriting:url,settings:format.settings)
        let pcm = AVAudioPCMBuffer(pcmFormat:format,frameCapacity:44100)!
        pcm.frameLength = 44100
        for n in 0..<44100 {
            let value = Float(sin(Double(n)*440*2*Double.pi/44100))*0.1
            pcm.floatChannelData![0][n] = value
            pcm.floatChannelData![1][n] = value
        }
        for _ in 0..<6 { try file.write(from:pcm) }
        return url
    }
    static func run(_ p: Player) async {
        let args = ProcessInfo.processInfo.arguments
        guard !once && (args.contains("--verify") || args.contains("--relaunch")) else { return }
        once = true
        do {
            if args.contains("--relaunch") {
                log = try String(contentsOf:path,encoding:.utf8)
                try expect(!p.library.stats.isEmpty && p.library.lists.first?.songs.count == 2 && p.library.custom["Test"] != nil,"RESTORED")
                return
            }
            report("Starting simulator tests")
            let url = try tone()
            let a = try Library.copy(url)
            var b = try Library.copy(url)
            b.title = "Second"
            let pl = Playlist(name:"Test")
            p.library.lists.append(pl)
            for s in [a,a,b] { p.library.add(s,to:pl.id) }
            try expect(p.library.lists[0].songs.count == 2 && abs(a.seconds-6)<0.1,"local import, duration and deduplication")
            p.play([a,b],shuffle:true)
            try await wait({ p.position > 0.9 },"local audio")
            p.setPlaying(false)
            let paused = p.position
            try await Task.sleep(nanoseconds:700_000_000)
            try expect(p.position == paused,"pause")
            p.applyEQ([5,2,1,-2,3,4])
            p.library.custom["Test"] = p.library.eq
            p.seek(3)
            p.setPlaying(true)
            try await wait({p.position > 3.4},"EQ and seek")
            try expect((p.library.stats[a.id]?.seconds ?? 100) < 3,"stats exclude seek")
            p.skip(1)
            try await wait({p.current?.id == b.id && p.position > 0.2},"next")
            p.skip(-1)
            try await wait({p.current?.id == a.id && p.position > 0.2},"previous")
            p.seek(5.3)
            try await wait({p.current?.id == b.id && p.position > 0.2},"auto advance")
            try expect(MPNowPlayingInfoCenter.default().nowPlayingInfo?[MPMediaItemPropertyTitle] as? String == "Second","Now Playing metadata")
            p.setPlaying(false)
            p.enableEQ(false)
            let catalog = Catalog.shared
            let rows = try await catalog.search("SoundHelix")
            try expect(rows.count > 2,"SoundCloud search")
            let image = await Covers.shared.load(rows.first(where: { $0.art != nil }) ?? rows[0])
            try expect(image != nil,"artwork")
            p.play([rows[0]])
            try await wait({p.position > 1.0},"native HLS",40)
            p.enableEQ(true)
            try await wait({p.position > 3 && !p.buffering},"live EQ",35)
            try expect(p.banner.isEmpty,"no EQ fallback")
            p.setPlaying(false)
            let feed = try await catalog.discover([rows[0]],refresh:true)
            try expect(!feed.isEmpty && !feed.contains(where:{$0.id == rows[0].id}),"recommendations")
            let (_,list) = try await catalog.playlist("37i9dQZF1DXcBWIGoYBM5M")
            try expect(!list.isEmpty,"Spotify playlist metadata")
            let results = try await catalog.search("spotify:track:"+list[0].id)
            try expect(!results.isEmpty,"Spotify track search")
            let item = Pending(id:"sample",title:"Test",artist:"Lunora")
            let song = Song(id:"1",title:"Test",artist:"Lunora",seconds:20)
            try expect(Catalog.match(item,[song]) != nil && Catalog.match(item,[b]) == nil,"match safeguards")
            p.save()
            report("COMPLETE")
        } catch { report("FAILED "+error.localizedDescription+" "+p.banner) }
    }
}
#endif
