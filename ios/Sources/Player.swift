import SwiftUI
import AVFoundation
import MediaPlayer

@MainActor
final class Player: ObservableObject {
    @Published var library = Library()
    @Published var current: Song?
    @Published var playing = false
    @Published var buffering = false
    @Published var position = 0.0
    @Published var banner = ""
    @Published var importID: UUID?
    @Published var importText = ""
    @Published var readingLink = false

    private var queue = [Song]()
    private var index = 0
    private var ticket = UUID()
    private var load: Task<Void,Never>?
    private var importing: Task<Void,Never>?
    private var artTask: Task<Void,Never>?
    private var artwork: MPMediaItemArtwork?
    private var node: EqualizedAudio?
    private var native: AVPlayer?
    private var endObserver: NSObjectProtocol?
    private var observers = [NSObjectProtocol]()
    private var timer: Timer?
    private var offset = 0.0
    private var last: (Double,TimeInterval)?
    private var unsaved = 0.0
    private var warmed = false
    private var interrupted = false
    private var canWrite = true
    private var titleID: UUID?
    private let session = AVAudioSession.sharedInstance()

    init() {
        do { library = try Library.read() }
        catch { canWrite = false; banner = "Błąd biblioteki. Zapis zablokowany, żeby chronić dane." }
        do { try session.setCategory(.playback,mode:.default) } catch { banner = error.localizedDescription }
        installRemote()
        timer = Timer.scheduledTimer(withTimeInterval:0.4,repeats:true) { [weak self] _ in
            Task { @MainActor in self?.tick() }
        }
        let nc = NotificationCenter.default
        observers.append(nc.addObserver(forName:AVAudioSession.interruptionNotification,object:nil,queue:.main) { [weak self] n in
            let type = n.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt
            let opts = n.userInfo?[AVAudioSessionInterruptionOptionKey] as? UInt ?? 0
            Task { @MainActor in
                guard let self = self else { return }
                if type == AVAudioSession.InterruptionType.began.rawValue {
                    self.interrupted = self.playing
                    self.setPlaying(false)
                } else if self.interrupted && AVAudioSession.InterruptionOptions(rawValue:opts).contains(.shouldResume) {
                    self.setPlaying(true)
                    self.interrupted = false
                }
            }
        })
        observers.append(nc.addObserver(forName:AVAudioSession.routeChangeNotification,object:nil,queue:.main) { [weak self] n in
            if (n.userInfo?[AVAudioSessionRouteChangeReasonKey] as? UInt) == AVAudioSession.RouteChangeReason.oldDeviceUnavailable.rawValue {
                Task { @MainActor in self?.setPlaying(false) }
            }
        })
    }

    func save() {
        guard canWrite else { return }
        do { try library.save(); unsaved = 0 }
        catch { banner = "Nie udało się zapisać biblioteki." }
    }

    func play(_ songs: [Song], index start: Int = 0, shuffle: Bool = false) {
        guard songs.indices.contains(start) else { return }
        queue = songs
        index = start
        if shuffle {
            let first = queue.remove(at:start)
            queue.shuffle()
            queue.insert(first,at:0)
            index = 0
        }
        begin(at:0)
    }

    func skip(_ step: Int) {
        guard !queue.isEmpty else { return }
        index = (index+step+queue.count)%queue.count
        begin(at:0)
    }

    private func teardown() {
        ticket = UUID()
        load?.cancel()
        if let end = endObserver { NotificationCenter.default.removeObserver(end); endObserver = nil }
        native?.pause()
        native = nil
        node?.stop()
        node = nil
        last = nil
        if unsaved > 0 { save() }
    }

    private func begin(at seconds: Double, autoplay: Bool = true, retry: Bool = false) {
        guard queue.indices.contains(index) else { return }
        teardown()
        let song = queue[index]
        let previous = current?.id
        current = song
        position = seconds
        offset = seconds
        playing = autoplay
        buffering = true
        warmed = false
        let key = ticket
        if previous != song.id { setArt(song) }
        publish()
        load = Task {
            do {
                let url: URL
                if let local = song.localURL { url = local }
                else { url = try await Catalog.shared.stream(song.id,refresh:retry) }
                guard ticket == key else { return }
                try session.setActive(true)
                if library.enabled || url.isFileURL {
                    do { try startEngine(url,at:seconds,key:key) }
                    catch { fallback(url,at:seconds,key:key) }
                } else { startNative(url,at:seconds,key:key,retry:retry) }
            } catch {
                if ticket == key { failure(error.localizedDescription) }
            }
        }
    }

    private func startEngine(_ url: URL, at: Double, key: UUID) throws {
        let engine = EqualizedAudio(library.enabled ? library.eq : [Float](repeating:0,count:6))
        node = engine
        engine.ended = { [weak self] in if self?.ticket == key { self?.finish() } }
        engine.ready = { [weak self] in
            if self?.ticket == key { self?.buffering = false; self?.publish() }
        }
        engine.failed = { [weak self] in
            guard let self = self, self.ticket == key else { return }
            self.fallback(url,at:self.position,key:key)
        }
        try engine.open(url,at:at)
        if !playing { engine.setPlaying(false) }
    }

    private func fallback(_ url: URL, at: Double, key: UUID) {
        node?.stop()
        node = nil
        if library.enabled { banner = "Ten format odtwarzam bez korektora." }
        startNative(url,at:at,key:key,retry:false)
    }

    private var retried = false
    private func startNative(_ url: URL, at: Double, key: UUID, retry: Bool) {
        let item = AVPlayerItem(url:url)
        item.preferredForwardBufferDuration = 8
        item.preferredPeakBitRate = 112000
        retried = retry
        let audio = AVPlayer(playerItem:item)
        native = audio
        endObserver = NotificationCenter.default.addObserver(forName:.AVPlayerItemDidPlayToEndTime,object:item,queue:.main) { [weak self] _ in
            Task { @MainActor in if self?.ticket == key { self?.finish() } }
        }
        if at > 0 { audio.seek(to:CMTime(seconds:at,preferredTimescale:600)) }
        if playing { audio.play() }
    }

    private func finish() {
        if index+1 < queue.count { skip(1) }
        else {
            teardown()
            playing = false
            buffering = false
            position = 0
            publish()
            try? session.setActive(false,options:.notifyOthersOnDeactivation)
        }
    }

    private func failure(_ text: String) {
        teardown()
        playing = false
        buffering = false
        banner = text
        publish()
        try? session.setActive(false,options:.notifyOthersOnDeactivation)
    }

    func setPlaying(_ play: Bool) {
        guard current != nil else { return }
        if play && node == nil && native == nil { begin(at:position); return }
        playing = play
        last = nil
        if play {
            try? session.setActive(true)
            native?.play()
        } else {
            native?.pause()
            save()
        }
        node?.setPlaying(play)
        publish()
    }

    func seek(_ target: Double) {
        guard let song = current, target.isFinite else { return }
        let at = min(max(0,target),max(0,song.seconds-0.1))
        if let native = native {
            last = nil
            position = at
            native.seek(to:CMTime(seconds:at,preferredTimescale:600),toleranceBefore:.zero,toleranceAfter:.zero)
            publish()
        } else { begin(at:at,autoplay:playing) }
    }

    func enableEQ(_ on: Bool) {
        guard on != library.enabled else { return }
        library.enabled = on
        save()
        if let song = current, song.file == nil && (playing || node != nil || native != nil) {
            begin(at:position,autoplay:playing)
        } else { node?.update(on ? library.eq : [Float](repeating:0,count:6)) }
    }

    func applyEQ(_ values: [Float]) {
        library.eq = values
        enableEQ(true)
        node?.update(values)
    }

    private func tick() {
        guard let song = current, playing else { return }
        let now = ProcessInfo.processInfo.systemUptime
        let t: Double
        if let audio = native {
            if audio.currentItem?.status == .failed || audio.status == .failed {
                if retried || song.file != nil { failure(Issue.unavailable.localizedDescription) }
                else { begin(at:position,retry:true) }
                return
            }
            let waiting = audio.timeControlStatus != .playing
            if waiting != buffering { buffering = waiting; publish() }
            guard !waiting else { last = nil; return }
            t = audio.currentTime().seconds
        } else if let engine = node, !buffering { t = offset+engine.time }
        else { return }
        guard t.isFinite && t >= 0 else { return }
        position = t
        if let (prior,clock) = last {
            let elapsed = now-clock, delta = t-prior
            if delta > 0 && delta <= elapsed+0.45 && elapsed > 0 && elapsed < 5 {
                let heard = min(delta,elapsed+0.05)
                library.stats[song.id,default:Listen(song:song)].seconds += heard
                unsaved += heard
                if unsaved >= 15 { save() }
            }
        }
        last = (t,now)
        if !warmed, index+1 < queue.count, song.seconds-position < 24, queue[index+1].file == nil {
            warmed = true
            let id = queue[index+1].id
            Task { _ = try? await Catalog.shared.stream(id) }
        }
    }

    private func setArt(_ song: Song) {
        artTask?.cancel()
        artwork = nil
        artTask = Task {
            guard let image = await Covers.shared.load(song), !Task.isCancelled, current?.id == song.id else { return }
            artwork = MPMediaItemArtwork(boundsSize:image.size) { _ in image }
            publish()
        }
    }

    private func publish() {
        guard let s = current else { return }
        var values: [String:Any] = [MPMediaItemPropertyTitle:s.title, MPMediaItemPropertyArtist:s.artist,
            MPMediaItemPropertyPlaybackDuration:s.seconds, MPNowPlayingInfoPropertyElapsedPlaybackTime:position,
            MPNowPlayingInfoPropertyPlaybackRate:playing && !buffering ? 1.0 : 0.0]
        if let art = artwork { values[MPMediaItemPropertyArtwork] = art }
        MPNowPlayingInfoCenter.default().nowPlayingInfo = values
    }

    private func installRemote() {
        let c = MPRemoteCommandCenter.shared()
        func bind(_ command: MPRemoteCommand, _ action: @escaping @MainActor (Player)->Void) {
            command.isEnabled = true
            command.addTarget { [weak self] _ in
                Task { @MainActor in if let player = self { action(player) } }
                return .success
            }
        }
        bind(c.playCommand) { $0.setPlaying(true) }
        bind(c.pauseCommand) { $0.setPlaying(false) }
        bind(c.togglePlayPauseCommand) { $0.setPlaying(!$0.playing) }
        bind(c.nextTrackCommand) { $0.skip(1) }
        bind(c.previousTrackCommand) { $0.skip(-1) }
        c.changePlaybackPositionCommand.isEnabled = true
        c.changePlaybackPositionCommand.addTarget { [weak self] event in
            guard let at = (event as? MPChangePlaybackPositionCommandEvent)?.positionTime else { return .commandFailed }
            Task { @MainActor in self?.seek(at) }
            return .success
        }
    }

    func importList(_ text: String) {
        guard let source = text.spotify("playlist") else { banner = "Podaj publiczny link do playlisty Spotify."; return }
        guard !readingLink && importID == nil else { return }
        if let existing = library.lists.first(where:{ $0.source == source }) { resume(existing.id); return }
        readingLink = true
        importing = Task {
            defer { readingLink = false }
            do {
                let (name,rows) = try await Catalog.shared.playlist(source)
                try Task.checkCancellation()
                let pl = Playlist(name:name,source:source,pending:rows)
                library.lists.append(pl)
                save()
                resume(pl.id)
            } catch { if !Task.isCancelled { banner = error.localizedDescription } }
        }
    }

    func cancelImport() {
        importing?.cancel()
        importID = nil
        readingLink = false
        importText = ""
    }

    func resume(_ id: UUID) {
        guard importID == nil, let pl = library.lists.first(where:{ $0.id == id }) else { return }
        guard !pl.pending.isEmpty else { banner = "Playlista jest już w bibliotece."; return }
        importID = id
        importing = Task {
            for (n,item) in pl.pending.enumerated() {
                if Task.isCancelled { return }
                importText = "\(n+1)/\(pl.pending.count)  ·  "+item.title
                let results = try? await Catalog.shared.search(item.artist+" "+item.title)
                guard !Task.isCancelled, let i = library.lists.firstIndex(where:{ $0.id == id }) else { return }
                if let song = Catalog.match(item,results ?? []) {
                    library.add(song,to:id)
                    library.lists[i].pending.removeAll { $0.id == item.id }
                    save()
                }
                try? await Task.sleep(nanoseconds:240_000_000)
            }
            guard !Task.isCancelled else { return }
            importID = nil
            importText = ""
            let missing = library.lists.first { $0.id == id }?.pending.count ?? 0
            banner = "Import zakończony. Bez dopasowania: \(missing)."
        }
    }
}

actor Covers {
    static let shared = Covers()
    private let cache = NSCache<NSString,UIImage>()
    private var jobs: [String:Task<UIImage?,Never>] = [:]
    init() { cache.totalCostLimit = 12*1024*1024 }

    func load(_ song: Song) async -> UIImage? {
        if let image = cache.object(forKey:song.id as NSString) { return image }
        if let job = jobs[song.id] { return await job.value }
        let job = Task<UIImage?,Never> {
            var data: Data?
            if let local = song.localURL {
                data = AVURLAsset(url:local).commonMetadata.first { $0.commonKey == .commonKeyArtwork }?.dataValue
            } else if let url = song.art, url.host?.hasSuffix(".sndcdn.com") == true {
                data = try? await HTTP.get(url,max:600000)
            }
            guard let bytes = data, let img = UIImage(data:bytes) else { return nil }
            return img.preparingThumbnail(of:CGSize(width:400,height:400)) ?? img
        }
        jobs[song.id] = job
        defer { jobs[song.id] = nil }
        if let img = await job.value {
            cache.setObject(img,forKey:song.id as NSString,cost:Int(img.size.width*img.size.height*4))
            return img
        }
        return nil
    }
}
