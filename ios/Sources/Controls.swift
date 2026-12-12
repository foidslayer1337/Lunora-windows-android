import SwiftUI
import AVKit
import MediaPlayer

struct Mini: View {
    @EnvironmentObject private var p: Player
    let song: Song
    @Binding var full: Bool
    @GestureState private var offset: CGFloat = 0

    var body: some View {
        VStack(spacing:4) {
            HStack(spacing:8) {
                Button { full = true } label: {
                    HStack { Artwork(song:song,size:44); SongLabel(song:song,active:true) }
                        .contentShape(Rectangle()).offset(x:offset).clipped()
                }.buttonStyle(.plain)
                if p.buffering { ProgressView().scaleEffect(0.75) }
                Button { p.setPlaying(!p.playing) } label: {
                    Image(systemName:p.playing ? "pause.fill":"play.fill").frame(width:38,height:44)
                }
                Button { p.skip(1) } label: { Image(systemName:"forward.end.fill").frame(width:36,height:44) }
            }
            ProgressView(value:min(1,p.position/max(1,song.seconds))).scaleEffect(x:1,y:0.55)
        }.padding(.horizontal,12).padding(.top,9).padding(.bottom,5).glass(22)
        .simultaneousGesture(DragGesture(minimumDistance:16)
            .updating($offset) { value,state,_ in state = value.translation.width*0.52 }
            .onEnded { v in
                if abs(v.translation.width) > max(45,abs(v.translation.height)) {
                    p.skip(v.translation.width < 0 ? 1 : -1)
                }
            })
    }
}

struct Route: UIViewRepresentable {
    func makeUIView(context: Context) -> AVRoutePickerView {
        let v = AVRoutePickerView()
        v.tintColor = .white
        v.activeTintColor = .systemMint
        return v
    }
    func updateUIView(_ uiView: AVRoutePickerView, context: Context) {}
}

struct Volume: UIViewRepresentable {
    func makeUIView(context: Context) -> MPVolumeView {
        let v = MPVolumeView()
        v.showsRouteButton = false
        v.tintColor = .systemMint
        return v
    }
    func updateUIView(_ uiView: MPVolumeView, context: Context) {}
}

struct NowPlaying: View {
    @EnvironmentObject private var p: Player
    @Environment(\.dismiss) private var dismiss
    @State private var editing: Double?
    @State private var eq = false

    var body: some View {
        ZStack {
            Backdrop()
            if let song = p.current {
                GeometryReader { geo in
                    ScrollView {
                        VStack(spacing:20) {
                            HStack {
                                Button { dismiss() } label: { Image(systemName:"chevron.down").frame(width:44,height:44) }
                                Spacer()
                                Text("TERAZ GRAM").font(.caption.bold()).foregroundColor(.secondary)
                                Spacer()
                                Button { eq = true } label: { Image(systemName:"slider.horizontal.3").frame(width:44,height:44) }
                            }
                            Artwork(song:song,size:max(140,min(geo.size.width-64,geo.size.height*0.42,420)))
                                .shadow(color:.black.opacity(0.35),radius:20,y:12)
                            HStack {
                                VStack(alignment:.leading,spacing:6) {
                                    Text(song.title).font(.title2.bold()).lineLimit(2)
                                    Text(song.artist).foregroundColor(.secondary).lineLimit(1)
                                }
                                Spacer()
                                AddSong(song:song)
                            }
                            VStack(spacing:0) {
                                Slider(value:Binding(get:{min(editing ?? p.position,max(song.seconds,1))},set:{editing = $0}),
                                       in:0...max(1,song.seconds),onEditingChanged:{ active in
                                    if !active, let at = editing { p.seek(at); editing = nil }
                                })
                                HStack {
                                    Text((editing ?? p.position).clock)
                                    Spacer()
                                    if p.buffering { ProgressView().scaleEffect(0.65) }
                                    Spacer()
                                    Text(song.seconds.clock)
                                }.font(.caption.monospacedDigit()).foregroundColor(.secondary)
                            }
                            HStack(spacing:38) {
                                Button { p.skip(-1) } label: { Image(systemName:"backward.end.fill").frame(width:46,height:50) }
                                Button { p.setPlaying(!p.playing) } label: {
                                    Image(systemName:p.playing ? "pause.fill":"play.fill").foregroundColor(.ink)
                                        .frame(width:74,height:74).background(Color.sea,in:Circle())
                                }
                                Button { p.skip(1) } label: { Image(systemName:"forward.end.fill").frame(width:46,height:50) }
                            }.font(.title).foregroundColor(.white)
                            HStack {
                                Image(systemName:"speaker.fill")
                                Volume().frame(height:32)
                                Route().frame(width:42,height:42)
                            }.padding(.horizontal,12).glass(20)
                        }.padding(.horizontal,24).padding(.bottom,22).frame(maxWidth:580)
                            .frame(maxWidth:.infinity)
                    }
                }
            }
        }.sheet(isPresented:$eq) { Equalizer() }
        .onChange(of:p.current?.id) { _ in editing = nil }
    }
}

struct Equalizer: View {
    @EnvironmentObject private var p: Player
    @Environment(\.dismiss) private var dismiss
    @State private var savePreset = false
    private var presets: [String:[Float]] { Library.presets.merging(p.library.custom) { first,_ in first } }
    private var name: String { presets.first(where: { $0.value == p.library.eq })?.key ?? "Ręcznie" }
    private let labels = ["60","150","400","1k","2,4k","15k"]
    private func point(_ i: Int, _ size: CGSize) -> CGPoint {
        CGPoint(x:14+(size.width-28)*CGFloat(i)/5,y:size.height*(12-CGFloat(p.library.eq[i]))/24)
    }
    private func curve(_ size: CGSize) -> Path {
        var path = Path()
        path.move(to:point(0,size))
        for i in 1..<6 {
            let a = point(i-1,size), b = point(i,size), x = (a.x+b.x)/2
            path.addCurve(to:b,control1:CGPoint(x:x,y:a.y),control2:CGPoint(x:x,y:b.y))
        }
        return path
    }
    private var graph: some View {
        GeometryReader { geo in
            let size = geo.size
            ZStack {
                Path { path in
                    for i in 0..<6 {
                        let x = point(i,size).x
                        path.move(to:CGPoint(x:x,y:0)); path.addLine(to:CGPoint(x:x,y:size.height))
                    }
                    path.move(to:CGPoint(x:0,y:size.height/2)); path.addLine(to:CGPoint(x:size.width,y:size.height/2))
                }.stroke(.white.opacity(0.12),lineWidth:1)
                Path { path in
                    path.addPath(curve(size))
                    path.addLine(to:CGPoint(x:size.width-14,y:size.height))
                    path.addLine(to:CGPoint(x:14,y:size.height)); path.closeSubpath()
                }.fill(LinearGradient(colors:[.sea.opacity(0.42),.clear],startPoint:.top,endPoint:.bottom))
                curve(size).stroke(Color.sea,lineWidth:3)
                ForEach(0..<6,id:\.self) { i in
                    Circle().fill(.white).frame(width:15,height:15).position(point(i,size))
                }
            }.contentShape(Rectangle())
                .gesture(DragGesture(minimumDistance:0).onChanged { value in
                    let i = min(5,max(0,Int(((value.startLocation.x-14)*5/max(1,size.width-28)).rounded())))
                    var bands = p.library.eq
                    bands[i] = Float(max(-12,min(12,(12-24*value.location.y/size.height).rounded())))
                    p.applyEQ(bands)
                }.onEnded { _ in p.save() })
        }.frame(height:205).padding(.vertical,12)
    }

    var body: some View {
        ZStack {
            Backdrop()
            ScrollView {
                VStack(alignment:.leading,spacing:20) {
                    HStack { Text("Korektor").font(.largeTitle.bold()); Spacer(); Button("Gotowe") { dismiss() } }
                    Toggle("Włączony",isOn:Binding(get:{p.library.enabled},set:p.enableEQ)).tint(.sea)
                    HStack {
                        Menu {
                            ForEach(presets.keys.sorted(),id:\.self) { key in
                                Button(key) { if let values = presets[key] { p.applyEQ(values); p.save() } }
                            }
                        } label: { Label(name,systemImage:"waveform") }
                        Spacer()
                        Button("Wyzeruj") { p.applyEQ([0,0,0,0,0,0]); p.save() }
                    }
                    VStack(spacing:6) {
                        Text("+12 dB").font(.caption2).foregroundColor(.secondary)
                        graph
                        Text("−12 dB").font(.caption2).foregroundColor(.secondary)
                        HStack(spacing:0) {
                            ForEach(0..<6,id:\.self) { i in
                                if i > 0 { Spacer(minLength:0) }
                                Text(labels[i]).font(.caption2.bold()).frame(width:28)
                            }
                        }
                    }.padding(16).glass()
                    Button("Zapisz preset") { savePreset = true }.buttonStyle(.borderedProminent).foregroundColor(.ink)
                }.padding(22).frame(maxWidth:580)
            }
        }.sheet(isPresented:$savePreset) {
            Entry(title:"Zapisz ustawienia",hint:"Nazwa presetu") { name in
                if Library.presets[name] == nil { p.library.custom[name] = p.library.eq; p.save() }
            }
        }
    }
}
