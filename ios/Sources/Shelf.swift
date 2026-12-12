import SwiftUI
import UniformTypeIdentifiers

struct ShelfRow: View {
    var list: Playlist
    var open: () -> Void
    var body: some View {
        Button(action:open) {
            HStack(spacing:14) {
                Artwork(song:list.songs.first,size:57)
                VStack(alignment:.leading,spacing:6) {
                    Text(list.name).font(.headline).foregroundColor(.white).lineLimit(1)
                    Text("\(list.songs.count) utw.  ·  "+list.songs.reduce(0.0){ $0+$1.seconds }.clock)
                        .font(.caption).foregroundColor(.secondary)
                }
                Spacer()
                Image(systemName:"chevron.right").foregroundColor(.secondary)
            }.padding(12).background(.white.opacity(0.06),in:RoundedRectangle(cornerRadius:20))
        }.buttonStyle(.plain)
    }
}

struct Shelf: View {
    @EnvironmentObject private var p: Player
    @Binding var selected: UUID?
    @State private var input: Input?
    @State private var deleting = false
    @State private var picker = false
    @State private var copying = false
    enum Input: String,Identifiable {
        case add, rename, spotify
        var id: String { rawValue }
    }
    private var current: Playlist? { p.library.lists.first { $0.id == selected } }

    var body: some View {
        VStack(alignment:.leading,spacing:13) {
            if let pl = current {
                HStack {
                    Button { selected = nil } label: { Label("Biblioteka",systemImage:"chevron.left") }
                    Spacer()
                    Menu {
                        Button("Zmień nazwę") { input = .rename }
                        Button("Dodaj pliki") { picker = true }
                        if let song = p.current {
                            Button("Dodaj grany utwór") { p.library.add(song,to:pl.id); p.save() }
                        }
                        Button("Usuń playlistę",role:.destructive) { deleting = true }
                    } label: { Image(systemName:"ellipsis.circle").font(.title2).frame(width:44,height:44) }
                }
                Text(pl.name).font(.largeTitle.bold())
                HStack {
                    Button {
                        guard !pl.songs.isEmpty else { return }
                        p.play(pl.songs,index:pl.shuffle ? Int.random(in:pl.songs.indices) : 0,shuffle:pl.shuffle)
                    } label: { Label("Odtwórz",systemImage:"play.fill").font(.subheadline.bold()).padding(.vertical,6) }
                        .buttonStyle(.borderedProminent).foregroundColor(.ink).disabled(pl.songs.isEmpty)
                    Spacer()
                    Toggle("Losowo",isOn:Binding(get:{pl.shuffle},set:{ value in
                        if let i = p.library.lists.firstIndex(where:{$0.id == pl.id}) {
                            p.library.lists[i].shuffle = value
                            p.save()
                        }
                    })).fixedSize().font(.subheadline)
                }
                Tracks(songs:pl.songs,listID:pl.id,shuffle:pl.shuffle)
                if !pl.pending.isEmpty && p.importID != pl.id {
                    Button("Ponów dopasowanie (\(pl.pending.count))") { p.resume(pl.id) }.buttonStyle(.bordered)
                    ForEach(pl.pending) { row in
                        if let link = URL(string:"https://open.spotify.com/track/"+row.id) {
                            Link(row.artist+" · "+row.title+" ↗",destination:link).font(.caption)
                        }
                    }
                }
            } else {
                HStack {
                    Button { input = .add } label: { Label("Nowa",systemImage:"plus") }
                        .buttonStyle(.borderedProminent).foregroundColor(.ink)
                    Button("Import ze Spotify") { input = .spotify }.buttonStyle(.bordered)
                }
                ForEach(p.library.lists) { pl in ShelfRow(list:pl) { selected = pl.id } }
                HStack {
                    Text("Na urządzeniu").font(.title2.bold())
                    Spacer()
                    Button { picker = true } label: { Image(systemName:"folder.badge.plus").frame(width:44,height:44) }
                }
                if p.library.files.isEmpty {
                    Button("Dodaj muzykę z Plików") { picker = true }.padCard()
                }
                Tracks(songs:p.library.files)
            }
            if copying { ProgressView("Dodaję pliki…") }
        }
        .sheet(item:$input) { type in
            switch type {
            case .add:
                Entry(title:"Nowa playlista",hint:"Nazwa") { name in
                    let list = Playlist(name:name)
                    p.library.lists.append(list)
                    p.save()
                    selected = list.id
                }
            case .rename:
                Entry(title:"Zmień nazwę",hint:"Nazwa",text:current?.name ?? "") { name in
                    if let i = p.library.lists.firstIndex(where:{$0.id == selected}) {
                        p.library.lists[i].name = name
                        p.save()
                    }
                }
            case .spotify:
                Entry(title:"Import ze Spotify",hint:"Wklej link do publicznej playlisty",action:p.importList)
            }
        }
        .confirmationDialog("Usunąć playlistę?",isPresented:$deleting,titleVisibility:.visible) {
            Button("Usuń playlistę",role:.destructive) {
                if p.importID == selected { p.cancelImport() }
                p.library.lists.removeAll { $0.id == selected }
                selected = nil
                p.save()
            }
        }
        .fileImporter(isPresented:$picker,allowedContentTypes:[.audio],allowsMultipleSelection:true) { result in
            guard let urls = try? result.get() else { return }
            let target = selected
            copying = true
            Task {
                let songs = await Task.detached(priority:.userInitiated) {
                    urls.compactMap { try? Library.copy($0) }
                }.value
                p.library.files.append(contentsOf:songs)
                if let id = target { for s in songs { p.library.add(s,to:id) } }
                p.save()
                copying = false
                if songs.count < urls.count { p.banner = "Część plików ma nieobsługiwany format." }
            }
        }
    }
}

struct Stats: View {
    @EnvironmentObject private var p: Player
    var body: some View {
        let rows = p.library.ranked
        let total = Int(rows.reduce(0) { $0+$1.seconds })
        VStack(alignment:.leading,spacing:18) {
            VStack(alignment:.leading,spacing:8) {
                Text("CZAS SŁUCHANIA").font(.caption.bold()).foregroundColor(.secondary)
                Text("\(total/60) min \(total%60) s").font(.system(size:36,weight:.bold,design:.rounded))
                    .monospacedDigit().foregroundColor(.sea)
                if let top = rows.first {
                    Text("ULUBIONY UTWÓR").font(.caption.bold()).foregroundColor(.secondary).padding(.top,10)
                    HStack { Artwork(song:top.song,size:60); SongLabel(song:top.song) }
                }
            }.padding(23).frame(maxWidth:.infinity,alignment:.leading).glass()
            Text("Najczęściej słuchane").font(.title2.bold())
            if rows.isEmpty { Text("Włącz muzykę, żeby zobaczyć swój ranking.").foregroundColor(.secondary) }
            ForEach(Array(rows.prefix(10)),id:\.song.id) { row in
                Button { p.play([row.song]) } label: {
                    HStack {
                        Artwork(song:row.song,size:46)
                        SongLabel(song:row.song,active:p.current?.id == row.song.id)
                        Text(row.seconds.clock).monospacedDigit().font(.caption).foregroundColor(.sea)
                    }
                }.buttonStyle(.plain)
            }
        }
    }
}
