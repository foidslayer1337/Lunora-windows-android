import SwiftUI
import UniformTypeIdentifiers
import AVKit

@main
struct Lunora: App {
    @StateObject private var player = Player()
    @Environment(\.scenePhase) private var phase
    var body: some Scene {
        WindowGroup {
            Home().environmentObject(player)
                .preferredColorScheme(.dark)
                .tint(.sea)
                .onChange(of:phase) { if $0 != .active { player.save() } }
                .task {
                    #if targetEnvironment(simulator) && DEBUG
                    await Check.run(player)
                    #endif
                }
        }
    }
}

extension Color {
    static let sea = Color(red:0.62,green:0.98,blue:0.85)
    static let ink = Color(red:0.04,green:0.08,blue:0.11)
}
extension Double {
    var clock: String {
        let n = isFinite ? Int(max(0,min(self,86400000))) : 0
        return String(format:"%d:%02d",n/60,n%60)
    }
}
extension String {
    var clean: String { trimmingCharacters(in:.whitespacesAndNewlines) }
}
extension View {
    @ViewBuilder func glass(_ radius: CGFloat = 24) -> some View {
        let shape = RoundedRectangle(cornerRadius:radius,style:.continuous)
        if #available(iOS 26.0, *) {
            self.glassEffect(.regular,in:shape)
        } else {
            self.background(.ultraThinMaterial,in:shape)
                .overlay(shape.stroke(.white.opacity(0.13),lineWidth:0.8))
        }
    }
    func padCard() -> some View {
        padding(18).frame(maxWidth:.infinity,alignment:.leading).background(.white.opacity(0.065),
            in:RoundedRectangle(cornerRadius:22,style:.continuous))
    }
}

struct Backdrop: View {
    var body: some View {
        ZStack {
            Color.ink
            RadialGradient(colors:[Color.teal.opacity(0.32),.clear],center:.topLeading,startRadius:5,endRadius:500)
            RadialGradient(colors:[Color.indigo.opacity(0.26),.clear],center:.bottomTrailing,startRadius:0,endRadius:480)
        }.ignoresSafeArea()
    }
}

struct Artwork: View {
    let song: Song?
    let size: CGFloat
    @State private var photo: UIImage?
    var body: some View {
        ZStack {
            LinearGradient(colors:[.teal.opacity(0.55),.indigo.opacity(0.6)],startPoint:.topLeading,endPoint:.bottomTrailing)
            Image(systemName:"moon.stars.fill").font(.system(size:size*0.39)).foregroundColor(.sea)
            if let photo = photo { Image(uiImage:photo).resizable().scaledToFill().frame(width:size,height:size) }
        }.frame(width:size,height:size)
            .clipShape(RoundedRectangle(cornerRadius:min(30,size*0.23),style:.continuous))
            .task(id:song?.id) {
                photo = nil
                if let song = song {
                    let result = await Covers.shared.load(song)
                    if !Task.isCancelled { photo = result }
                }
            }
    }
}

struct SongLabel: View {
    let song: Song
    var active = false
    var body: some View {
        VStack(alignment:.leading,spacing:4) {
            Text(song.title).font(.subheadline.weight(.semibold)).foregroundColor(active ? .sea : .white)
            Text(song.artist).font(.caption).foregroundColor(.secondary)
        }.lineLimit(1).frame(maxWidth:.infinity,alignment:.leading)
    }
}

struct AddSong: View {
    @EnvironmentObject private var p: Player
    let song: Song
    @State private var new = false
    var body: some View {
        Menu {
            Button { new = true } label: { Label("Nowa playlista",systemImage:"plus") }
            ForEach(p.library.lists) { list in
                Button {
                    p.library.add(song,to:list.id)
                    p.save()
                } label: {
                    Label(list.name,systemImage:list.songs.contains(where:{$0.id == song.id}) ? "checkmark":"music.note.list")
                }
            }
        } label: {
            Image(systemName:"plus.circle").font(.title3).foregroundColor(.sea).frame(width:38,height:44)
        }.accessibilityLabel("Dodaj do playlisty")
        .sheet(isPresented:$new) {
            Entry(title:"Nowa playlista",hint:"Nazwa") { name in
                p.library.lists.append(Playlist(name:name,songs:[song]))
                p.save()
            }
        }
    }
}

struct Tracks: View {
    @EnvironmentObject private var p: Player
    let songs: [Song]
    var listID: UUID?
    var shuffle = false
    func move(_ from: Int, _ step: Int) {
        guard let i = p.library.lists.firstIndex(where:{ $0.id == listID }) else { return }
        let song = p.library.lists[i].songs.remove(at:from)
        if step != 0 { p.library.lists[i].songs.insert(song,at:from+step) }
        p.save()
    }
    var body: some View {
        LazyVStack(spacing:4) {
            ForEach(songs.indices,id:\.self) { i in
                let s = songs[i]
                let selected = p.current?.id == s.id
                HStack(spacing:4) {
                    Button { p.play(songs,index:i,shuffle:shuffle) } label: {
                        HStack(spacing:10) {
                            Artwork(song:s,size:47)
                            SongLabel(song:s,active:selected)
                            Text(s.seconds.clock).monospacedDigit().font(.caption).foregroundColor(.secondary)
                        }.contentShape(Rectangle())
                    }.buttonStyle(.plain)
                    AddSong(song:s)
                    if listID != nil {
                        Menu {
                            if i > 0 { Button("W górę") { move(i,-1) } }
                            if i+1 < songs.count { Button("W dół") { move(i,1) } }
                            Button("Usuń z playlisty",role:.destructive) { move(i,0) }
                        } label: { Image(systemName:"ellipsis").frame(width:28,height:44) }
                    }
                }.padding(7).background(selected ? Color.sea.opacity(0.13):.clear,
                                        in:RoundedRectangle(cornerRadius:16,style:.continuous))
            }
        }
    }
}

struct Entry: View {
    @Environment(\.dismiss) private var dismiss
    var title: String
    var hint: String
    @State var text = ""
    var action: (String) -> Void
    var body: some View {
        ZStack {
            Backdrop()
            VStack(alignment:.leading,spacing:22) {
                HStack {
                    Text(title).font(.title2.bold())
                    Spacer()
                    Button("Anuluj") { dismiss() }
                }
                TextField(hint,text:$text).textInputAutocapitalization(.never).disableAutocorrection(true).padCard()
                Button {
                    action(text.clean)
                    dismiss()
                } label: {
                    Text("Zatwierdź").bold().frame(maxWidth:.infinity).padding(10)
                }.buttonStyle(.borderedProminent).foregroundColor(.ink).disabled(text.clean.isEmpty)
                Spacer()
            }.padding(24)
        }
    }
}

enum Tab: String, CaseIterable {
    case feed = "Dla Ciebie", search = "Szukaj", library = "Biblioteka", stats = "Statystyki"
    var icon: String {
        switch self {
        case .feed: return "sparkles"
        case .search: return "magnifyingglass"
        case .library: return "rectangle.stack.fill"
        case .stats: return "chart.bar.fill"
        }
    }
}

struct Home: View {
    @EnvironmentObject private var p: Player
    @State private var tab = Tab.feed
    @State private var full = false
    @State private var eq = false
    @State private var feed = [Song]()
    @State private var refreshing = false
    @State private var query = ""
    @State private var search = [Song]()
    @State private var busy = false
    @State private var searched = false
    @State private var job: Task<Void,Never>?
    @State private var selected: UUID?
    @State private var revision = 0
    @FocusState private var keyboard: Bool
    var body: some View {
        ZStack {
            Backdrop()
            ScrollView {
                VStack(alignment:.leading,spacing:18) {
                    HStack {
                        Label("LUNORA",systemImage:"moon.stars.fill").font(.caption.bold()).foregroundColor(.sea)
                        Spacer()
                        Button { eq = true } label: { Image(systemName:"slider.horizontal.3").frame(width:44,height:40).glass(20) }
                            .accessibilityLabel("Korektor")
                    }
                    if selected == nil || tab != .library {
                        Text(tab.rawValue).font(.largeTitle.bold())
                    }
                    if p.readingLink || p.importID != nil {
                        HStack {
                            ProgressView()
                            Text(p.importText.isEmpty ? "Pobieram playlistę…":p.importText).lineLimit(1).font(.caption)
                            Spacer()
                            Button("Zatrzymaj") { p.cancelImport() }.font(.caption)
                        }.padCard()
                    }
                    switch tab {
                    case .feed: recommendations
                    case .library: Shelf(selected:$selected)
                    case .stats: Stats()
                    case .search: searchView
                    }
                }.frame(maxWidth:720,alignment:.leading).padding(.horizontal,16).padding(.bottom,16)
            }.id(tab)
        }
        .safeAreaInset(edge:.bottom,spacing:0) {
            VStack(spacing:9) {
                if !p.banner.isEmpty {
                    Button { p.banner = "" } label: {
                        HStack { Text(p.banner).font(.footnote); Spacer(); Image(systemName:"xmark") }.padding(12)
                    }.glass(16)
                }
                if let s = p.current { Mini(song:s,full:$full) }
                if !keyboard {
                    Tabs(tab:$tab).onChange(of:tab) { new in
                        if new != .library { selected = nil }
                    }
                }
            }.frame(maxWidth:720).padding(.horizontal,12).padding(.bottom,5)
        }
        .sheet(isPresented:$full) { NowPlaying() }
        .sheet(isPresented:$eq) { Equalizer() }
        .onChange(of:p.banner) { value in
            if !value.isEmpty {
                Task {
                    try? await Task.sleep(nanoseconds:5_000_000_000)
                    if p.banner == value { p.banner = "" }
                }
            }
        }
    }

    private var recommendations: some View {
        VStack(alignment:.leading,spacing:14) {
            if p.library.all.contains(where:{$0.file == nil}) {
                HStack {
                    Text("Na podstawie Twoich playlist").font(.subheadline).foregroundColor(.secondary)
                    Spacer()
                    if refreshing { ProgressView() }
                    else { Button { revision += 1 } label: { Image(systemName:"arrow.clockwise").padding(8) } }
                }
                Tracks(songs:feed)
                if !refreshing && feed.isEmpty { Text("Brak propozycji. Spróbuj odświeżyć miks.").foregroundColor(.secondary) }
            } else {
                VStack(alignment:.leading,spacing:16) {
                    Image(systemName:"waveform").font(.system(size:44)).foregroundColor(.sea)
                    Text("Twój pierwszy miks").font(.title2.bold())
                    Text("Dodaj utwory z SoundCloud do playlisty, a znajdziesz tu podobne brzmienia.").foregroundColor(.secondary)
                    Button("Znajdź muzykę") { tab = .search }.buttonStyle(.borderedProminent).foregroundColor(.ink)
                }.padding(24).frame(maxWidth:.infinity,alignment:.leading).glass()
            }
            if !p.library.lists.isEmpty {
                Text("Twoje playlisty").font(.title2.bold())
                ForEach(p.library.lists.prefix(4)) { pl in
                    ShelfRow(list:pl) { selected = pl.id; tab = .library }
                }
            }
        }.task(id:revision) {
            refreshing = true
            let songs = p.library.all
            let result = try? await Catalog.shared.discover(songs,refresh:revision > 0)
            if !Task.isCancelled {
                feed = result ?? []
                refreshing = false
            }
        }
    }

    private var searchView: some View {
        VStack(spacing:12) {
            HStack {
                Image(systemName:"magnifyingglass")
                TextField("Utwór, wykonawca lub link Spotify",text:$query).focused($keyboard)
                    .submitLabel(.search).onSubmit(runSearch).disableAutocorrection(true)
                if busy { ProgressView() }
                else { Button(action:runSearch) { Image(systemName:"arrow.right.circle.fill").font(.title2) } }
            }.padding(14).glass(18)
            if keyboard { Button("Schowaj klawiaturę") { keyboard = false }.font(.caption) }
            if searched && !busy && search.isEmpty { Text("Brak wyników").foregroundColor(.secondary) }
            Tracks(songs:search)
        }
    }

    private func runSearch() {
        keyboard = false
        let text = query.clean
        guard !text.isEmpty else { return }
        job?.cancel()
        if text.spotify("playlist") != nil {
            busy = false
            tab = .library
            p.importList(text)
            return
        }
        busy = true
        job = Task {
            do {
                let found = try await Catalog.shared.search(text)
                if !Task.isCancelled { search = found; searched = true }
            } catch { if !Task.isCancelled { p.banner = error.localizedDescription } }
            if !Task.isCancelled { busy = false }
        }
    }
}

struct Tabs: View {
    @Binding var tab: Tab
    @State private var finger: CGFloat?
    var body: some View {
        GeometryReader { geo in
            let width = geo.size.width/4
            let index = Tab.allCases.firstIndex(of:tab) ?? 0
            let x = min(max(finger ?? (CGFloat(index)+0.5)*width,width/2),geo.size.width-width/2)
            ZStack(alignment:.leading) {
                Capsule().fill(Color.sea.opacity(0.16)).overlay(Capsule().stroke(Color.sea.opacity(0.25)))
                    .frame(width:width,height:52).offset(x:x-width/2)
                HStack(spacing:0) {
                    ForEach(Tab.allCases,id:\.self) { item in
                        Button { withAnimation(.spring(response:0.32,dampingFraction:0.78)) { tab = item } } label: {
                            VStack(spacing:4) {
                                Image(systemName:item.icon).font(.system(size:17,weight:.semibold))
                                Text(item.rawValue).font(.system(size:10,weight:.semibold)).lineLimit(1).minimumScaleFactor(0.7)
                            }.frame(width:width,height:52).contentShape(Rectangle())
                        }.foregroundColor(tab == item ? .sea : .secondary)
                    }
                }
            }.simultaneousGesture(DragGesture(minimumDistance:8).onChanged { finger = $0.location.x }.onEnded { v in
                withAnimation(.spring(response:0.32,dampingFraction:0.8)) {
                    tab = Tab.allCases[min(3,max(0,Int(v.location.x/max(1,width))))]
                    finger = nil
                }
            })
        }.frame(height:52).padding(5).glass(32)
    }
}
