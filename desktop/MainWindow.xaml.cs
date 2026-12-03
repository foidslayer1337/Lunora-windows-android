using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using System.Windows.Shapes;
using System.Windows.Threading;
using Microsoft.Win32;
using Windows.Media;
using Windows.Storage.Streams;
using Path=System.IO.Path;
namespace Lunora;

public partial class MainWindow : Window
{
    private readonly Library library=Library.Open();
    private readonly Catalog catalog=new();
    private readonly Playback audio;
    private readonly DispatcherTimer timer=new(){Interval=TimeSpan.FromMilliseconds(450)};
    private readonly CancellationTokenSource life=new();
    private CancellationTokenSource? search,import,cover;
    private Playlist? detail;
    private List<Song> results=[];
    private string? artKey;
    private SystemMediaTransportControls? system;
    private bool ready,seeking,settingPreset;
    private int dragged=-1;
    private Point miniStart;
    private readonly Dictionary<string,double[]> defaults=new(){["Płasko"]=[0,0,0,0,0,0],["Bas"]=[6,4,1,0,-1,0],["Wokal"]=[-3,-2,2,4,3,0],["Hip-hop"]=[5,3,-2,1,-1,4]};
    public MainWindow(string[] args)
    {
        InitializeComponent();Icon=(DrawingImage)FindResource("Mark");
        audio=new(catalog,library,Dispatcher);audio.Changed+=Refresh;audio.Message+=s=>Status.Text=s;
        Volume.Value=library.Volume;EqOn.IsChecked=library.Eq;RefreshPresets();
        foreach(string hz in new[]{"60 Hz","150 Hz","400 Hz","1 kHz","2,4 kHz","15 kHz"})Bands.Children.Add(new TextBlock{Text=hz,HorizontalAlignment=HorizontalAlignment.Center,FontSize=12});
        AttachMenu(Results);AttachMenu(Tracks);ready=true;
        timer.Tick+=(_,_)=>Tick();Loaded+=(_,_)=>{SetupSystem();Refresh();Go(SearchPage);if(args.Length>0)LoadFiles(args);};
        StateChanged+=(_,_)=>UpdateTimer();
        Closing+=(_,_)=>{life.Cancel();search?.Cancel();import?.Cancel();cover?.Cancel();timer.Stop();if(system!=null)system.IsEnabled=false;ready=false;audio.Dispose();library.Save();};
    }
    private void Go(FrameworkElement page)
    {
        SearchPage.Visibility=page==SearchPage?Visibility.Visible:Visibility.Collapsed;
        LibraryPage.Visibility=page==LibraryPage?Visibility.Visible:Visibility.Collapsed;
        PlayerPage.Visibility=page==PlayerPage?Visibility.Visible:Visibility.Collapsed;
        foreach(var pair in new[]{(SearchTab,(FrameworkElement)SearchPage),(LibraryTab,(FrameworkElement)LibraryPage),(PlayerTab,(FrameworkElement)PlayerPage)})
            pair.Item1.BorderBrush=pair.Item2==page?(Brush)FindResource("Mint"):Brushes.SlateGray;
        if(page==PlayerPage)DrawCurve();
    }
    private void PageClick(object s,RoutedEventArgs e){if(s==LibraryTab){ShowShelf();Go(LibraryPage);}else Go(s==SearchTab?SearchPage:PlayerPage);}
    private async void SearchClick(object s,RoutedEventArgs e)=>await Search();
    private async void QueryKey(object s,KeyEventArgs e){if(e.Key==Key.Enter){e.Handled=true;await Search();}}
    private async Task Search()
    {
        string q=Query.Text.Trim();if(q=="")return;
        if(Catalog.PlaylistId(q) is {} id){await Import(id);return;}
        search?.Cancel();var run=CancellationTokenSource.CreateLinkedTokenSource(life.Token);search=run;
        Status.Text="Szukam na SoundCloud…";
        try{var songs=await catalog.Search(q,run.Token);run.Token.ThrowIfCancellationRequested();results=songs;Results.ItemsSource=results;Status.Text=songs.Count==0?"Brak wyników.":"";}
        catch(OperationCanceledException) when(run.IsCancellationRequested){}
        catch(Exception ex){if(!run.IsCancellationRequested)Status.Text=ex.Message;}
        finally{if(search==run)search=null;run.Dispose();}
    }
    private void PlaySelected(ListBox list)
    {
        if(list.SelectedIndex<0)return;
        if(list==Results)audio.Start(results,list.SelectedIndex,null);
        else if(detail!=null)audio.Start(detail.Songs,list.SelectedIndex,detail);
    }
    private void PlayRow(object s,MouseButtonEventArgs e){if(ItemsControl.ContainerFromElement((ListBox)s,(DependencyObject)e.OriginalSource)!=null)PlaySelected((ListBox)s);}
    private void RowKey(object s,KeyEventArgs e){if(e.Key==Key.Enter){PlaySelected((ListBox)s);e.Handled=true;}}
    private void AttachMenu(ListBox list)
    {
        list.PreviewMouseRightButtonDown+=(_,e)=>{if(ItemsControl.ContainerFromElement(list,(DependencyObject)e.OriginalSource) is ListBoxItem row)row.IsSelected=true;};
        list.ContextMenu=new ContextMenu();
        list.ContextMenuOpening+=(_,e)=>{
            if(list.SelectedItem is not Song song){e.Handled=true;return;}
            var menu=list.ContextMenu;menu.Items.Clear();
            void Action(string name,Action act){var item=new MenuItem{Header=name};item.Click+=(_,_)=>act();menu.Items.Add(item);}
            Action("Odtwórz",()=>PlaySelected(list));Action("Dodaj do playlisty",()=>ChooseList(song));
            if(list!=Tracks||detail==null)return;
            Action("Przesuń wyżej",()=>MoveSong(song,-1));Action("Przesuń niżej",()=>MoveSong(song,1));
            Action("Usuń z playlisty",()=>{detail.Songs.Remove(song);SaveDetail();});
        };
        // A placeholder lets WPF raise ContextMenuOpening on the first right click.
        list.ContextMenu.Items.Add(new MenuItem{Header="Odtwórz"});
    }
    private void MoveSong(Song song,int step){if(detail==null)return;int n=detail.Songs.IndexOf(song),to=n+step;if(n<0||to<0||to>=detail.Songs.Count)return;detail.Songs.RemoveAt(n);detail.Songs.Insert(to,song);SaveDetail();Tracks.SelectedIndex=to;}
    private void ShowShelf()
    {
        detail=null;LibraryTitle.Text="Biblioteka";Shelf.Visibility=ShelfTools.Visibility=Visibility.Visible;
        Detail.Visibility=DetailTools.Visibility=Visibility.Collapsed;Shelf.ItemsSource=library.Playlists;Shelf.Items.Refresh();
    }
    private void ShowList(Playlist p)
    {
        detail=p;Go(LibraryPage);LibraryTitle.Text=p.Name;Shelf.Visibility=ShelfTools.Visibility=Visibility.Collapsed;
        Detail.Visibility=DetailTools.Visibility=Visibility.Visible;Tracks.ItemsSource=p.Songs;Tracks.Items.Refresh();
        Shuffle.IsChecked=p.Shuffle;Misses.ItemsSource=p.Missing;Misses.Items.Refresh();
        MissPanel.Visibility=p.Missing.Count>0?Visibility.Visible:Visibility.Collapsed;MissPanel.Header="Bez dopasowania ("+p.Missing.Count+")";
    }
    private void SaveDetail(){library.Save();if(detail!=null)ShowList(detail);}
    private void BackShelf(object s,RoutedEventArgs e)=>ShowShelf();
    private void OpenPlaylist(object s,MouseButtonEventArgs e){if(Shelf.SelectedItem is Playlist p)ShowList(p);}
    private void ShelfKey(object s,KeyEventArgs e){if(e.Key==Key.Enter&&Shelf.SelectedItem is Playlist p)ShowList(p);}
    private void NewList(object s,RoutedEventArgs e){if(Prompt("Nowa playlista","Nazwa playlisty") is {} name){var p=new Playlist{Name=name};library.Playlists.Add(p);library.Save();ShowList(p);}}
    private void RenameList(object s,RoutedEventArgs e){if(detail!=null&&Prompt("Zmień nazwę","Nazwa playlisty",detail.Name) is {} name){detail.Name=name;SaveDetail();}}
    private void ShuffleChanged(object s,RoutedEventArgs e){if(detail==null)return;detail.Shuffle=Shuffle.IsChecked==true;audio.Reorder(detail);library.Save();}
    private void Add(Song song,Playlist p)
    {
        if(p.Songs.Any(t=>t.Key==song.Key)){Status.Text="Utwór jest już na tej playliście.";return;}
        p.Songs.Add(new Song{Name=song.Name,Artist=song.Artist,Image=song.Image,Id=song.Id,FilePath=song.FilePath});SaveDetail();Status.Text="Dodano do "+p.Name;
    }
    private void SaveCurrent(object s,RoutedEventArgs e){if(audio.Current is {} song && detail!=null)Add(song,detail);}
    private void AddCurrent(object s,RoutedEventArgs e){if(audio.Current is {} song)ChooseList(song);}
    private void ChooseList(Song song)
    {
        var menu=new ContextMenu();
        foreach(var p in library.Playlists){var item=new MenuItem{Header=p.Name};item.Click+=(_,_)=>Add(song,p);menu.Items.Add(item);}
        var create=new MenuItem{Header="＋ Nowa playlista"};create.Click+=(_,_)=>{if(Prompt("Nowa playlista","Nazwa playlisty") is {} n){var p=new Playlist{Name=n};library.Playlists.Add(p);Add(song,p);}};menu.Items.Add(create);
        menu.PlacementTarget=this;menu.IsOpen=true;
    }
    private void OpenFiles(object s,RoutedEventArgs e)
    {
        var d=new OpenFileDialog{Multiselect=true,Filter="Pliki audio|*.mp3;*.wav;*.flac;*.ogg;*.opus;*.m4a;*.aac;*.wma;*.aiff|Wszystkie pliki|*.*"};
        if(d.ShowDialog(this)==true)LoadFiles(d.FileNames);
    }
    private void LoadFiles(IEnumerable<string> paths)
    {
        try{var songs=paths.Where(File.Exists).Select(Library.Local).ToList();if(songs.Count==0)return;results=songs;Results.ItemsSource=songs;Go(SearchPage);audio.Start(songs,0,null);}
        catch(Exception ex){Status.Text=ex.Message;}
    }
    private async void ImportClick(object s,RoutedEventArgs e)
    {
        if(Prompt("Import ze Spotify","Link do publicznej playlisty") is not {} link)return;
        if(Catalog.PlaylistId(link) is {} id)await Import(id);else Status.Text="Wklej link do publicznej playlisty Spotify.";
    }
    private async Task Import(string id)
    {
        if(import!=null){Status.Text="Import już trwa.";return;}
        var run=CancellationTokenSource.CreateLinkedTokenSource(life.Token);import=run;
        CancelImport.Visibility=Visibility.Visible;
        try{
            Status.Text="Odczytuję publiczną playlistę…";var (name,rows)=await catalog.ReadPlaylist(id,run.Token);
            var p=library.Playlists.FirstOrDefault(x=>x.Spotify==id);
            if(p==null){p=new Playlist{Name=name,Spotify=id};library.Playlists.Add(p);library.Save();}
            ShowList(p);int n=0;
            foreach(var t in rows){
                run.Token.ThrowIfCancellationRequested();n++;
                if(p.Songs.Any(s=>s.ImportKey==t.Key))continue;
                Status.Text=$"Import {n}/{rows.Count} · {t.Artist} — {t.Name}";
                var match=Catalog.Match(t,await catalog.Search(t.Artist+" "+t.Name,run.Token));run.Token.ThrowIfCancellationRequested();
                p.Missing.RemoveAll(x=>x.Key==t.Key);
                if(match!=null){match.ImportKey=t.Key;p.Songs.Add(match);}else p.Missing.Add(t);
                library.Save();if(detail==p){Tracks.Items.Refresh();Misses.Items.Refresh();}
            }
            if(detail==p)ShowList(p);Status.Text=$"Import zakończony. Utwory: {p.Songs.Count}. Bez dopasowania: {p.Missing.Count}.";
        }catch(OperationCanceledException) when(run.IsCancellationRequested){Status.Text="Import zatrzymany. Ponowne wklejenie linku wznowi import.";}
        catch(Exception ex){Status.Text=ex.Message;}
        finally{import=null;run.Dispose();CancelImport.Visibility=Visibility.Collapsed;if(detail!=null)ShowList(detail);}
    }
    private void StopImport(object s,RoutedEventArgs e)=>import?.Cancel();
    private void OpenOriginal(object s,MouseButtonEventArgs e){if(Misses.SelectedItem is Missing m && System.Text.RegularExpressions.Regex.IsMatch(m.Id,"^[a-zA-Z0-9]{22}$"))Process.Start(new ProcessStartInfo("https://open.spotify.com/track/"+m.Id){UseShellExecute=true});}
    private string? Prompt(string title,string hint,string value="")
    {
        var win=new Window{Owner=this,Title=title,Width=400,Height=176,WindowStartupLocation=WindowStartupLocation.CenterOwner,ResizeMode=ResizeMode.NoResize,Background=Background};
        var box=new StackPanel{Margin=new Thickness(16)};var input=new TextBox{Text=value,MaxLength=500,Margin=new Thickness(0,5,0,8)};
        box.Children.Add(new TextBlock{Text=hint});box.Children.Add(input);var ok=new Button{Content="Zatwierdź",IsDefault=true,HorizontalAlignment=HorizontalAlignment.Right};
        ok.Click+=(_,_)=>{if(!string.IsNullOrWhiteSpace(input.Text))win.DialogResult=true;};box.Children.Add(ok);win.Content=box;win.Loaded+=(_,_)=>{input.Focus();input.SelectAll();};win.PreviewKeyDown+=(_,e)=>{if(e.Key==Key.Escape)win.Close();};
        return win.ShowDialog()==true?input.Text.Trim():null;
    }

    private void Refresh()
    {
        if(!ready)return;
        var song=audio.Current;
        MiniTitle.Text=TrackTitle.Text=song?.Name??"Wybierz utwór";MiniArtist.Text=TrackArtist.Text=song?.Artist??"";
        Toggle.Content=audio.Playing?"Ⅱ":"▶";Toggle.IsEnabled=song!=null;Prev.IsEnabled=audio.CanPrev;Next.IsEnabled=audio.CanNext;
        if(song?.Image!=artKey){artKey=song?.Image;LoadArt(artKey);}
        if(system!=null){
            system.IsPlayEnabled=system.IsPauseEnabled=song!=null;system.IsNextEnabled=audio.CanNext;system.IsPreviousEnabled=audio.CanPrev;
            system.PlaybackStatus=audio.Playing?MediaPlaybackStatus.Playing:song!=null?MediaPlaybackStatus.Paused:MediaPlaybackStatus.Stopped;
            if(song!=null){
                var d=system.DisplayUpdater;d.Type=MediaPlaybackType.Music;d.MusicProperties.Title=song.Name;d.MusicProperties.Artist=song.Artist;
                if(Uri.TryCreate(song.Image,UriKind.Absolute,out var uri) && uri.Scheme=="https")d.Thumbnail=RandomAccessStreamReference.CreateFromUri(uri);else d.Thumbnail=null;
                d.Update();
            }
        }
        Tick();UpdateTimer();
    }
    private void UpdateTimer(){if(ready && audio.Playing && WindowState!=WindowState.Minimized)timer.Start();else timer.Stop();}
    private async void LoadArt(string? source)
    {
        cover?.Cancel();Artwork.Source=MiniArt.Source=null;
        if(string.IsNullOrEmpty(source))return;
        var run=CancellationTokenSource.CreateLinkedTokenSource(life.Token);cover=run;
        try{
            byte[] data;
            if(Uri.TryCreate(source,UriKind.Absolute,out var uri)&&uri.Scheme=="https"){
                using var response=await Catalog.Http.GetAsync(uri,System.Net.Http.HttpCompletionOption.ResponseHeadersRead,run.Token);
                response.EnsureSuccessStatusCode();if(response.Content.Headers.ContentLength>8_000_000)return;
                using var bounded=new MemoryStream();using var input=await response.Content.ReadAsStreamAsync(run.Token);
                var buf=new byte[16384];int len;
                while((len=await input.ReadAsync(buf,run.Token))>0){if(bounded.Length+len>8_000_000)return;bounded.Write(buf,0,len);}data=bounded.ToArray();
            }else if(File.Exists(source)&&new FileInfo(source).Length<=12_000_000)data=await File.ReadAllBytesAsync(source,run.Token);
            else return;
            using var stream=new MemoryStream(data);var image=new BitmapImage();image.BeginInit();image.StreamSource=stream;image.CacheOption=BitmapCacheOption.OnLoad;image.DecodePixelWidth=220;image.EndInit();image.Freeze();
            if(!run.IsCancellationRequested)Artwork.Source=MiniArt.Source=image;
        }catch(Exception ex) when(ex is IOException or NotSupportedException or FormatException or OperationCanceledException or System.Net.Http.HttpRequestException){}
        finally{if(cover==run)cover=null;run.Dispose();}
    }
    private void Tick()
    {
        long duration=audio.Duration,pos=audio.Position;Seek.IsEnabled=duration>0;
        if(!seeking)Seek.Value=duration>0?1000d*pos/duration:0;
        static string Stamp(long ms)=>$"{ms/60000}:{ms/1000%60:00}";
        Clock.Text=Stamp(pos)+" / "+Stamp(duration);
    }
    private void NextSong(object s,RoutedEventArgs e)=>audio.Skip(1);
    private void Previous(object s,RoutedEventArgs e)=>audio.Skip(-1);
    private void TogglePlay(object s,RoutedEventArgs e)=>audio.Toggle();
    private void MiniDown(object s,MouseButtonEventArgs e){miniStart=e.GetPosition(Mini);Mini.CaptureMouse();}
    private void MiniUp(object s,MouseButtonEventArgs e){if(!Mini.IsMouseCaptured)return;var dx=e.GetPosition(Mini).X-miniStart.X;Mini.ReleaseMouseCapture();if(Math.Abs(dx)>40)audio.Skip(dx<0?1:-1);else Go(PlayerPage);}
    private void VolumeChanged(object s,RoutedPropertyChangedEventArgs<double> e){if(ready)audio.SetVolume((int)e.NewValue);}
    private void SeekDown(object s,MouseButtonEventArgs e)=>seeking=true;
    private void SeekUp(object s,MouseButtonEventArgs e){if(seeking){seeking=false;audio.Seek((long)(Seek.Value*audio.Duration/1000));}}
    private void SeekKey(object s,KeyEventArgs e){if(e.Key is Key.Left or Key.Right or Key.Home or Key.End)audio.Seek((long)(Seek.Value*audio.Duration/1000));}
    private void SetupSystem()
    {
        try{
            system=SystemMediaTransportControlsInterop.GetForWindow(new WindowInteropHelper(this).Handle);
            system.IsEnabled=true;system.ButtonPressed+=(_,e)=>Dispatcher.InvokeAsync(()=>{
                if(!ready)return;
                switch(e.Button){case SystemMediaTransportControlsButton.Next:audio.Skip(1);break;case SystemMediaTransportControlsButton.Previous:audio.Skip(-1);break;
                    case SystemMediaTransportControlsButton.Play:if(!audio.Playing)audio.Toggle();break;case SystemMediaTransportControlsButton.Pause:if(audio.Playing)audio.Toggle();break;}
            });
            system.PlaybackPositionChangeRequested+=(_,e)=>Dispatcher.InvokeAsync(()=>{if(ready)audio.Seek((long)e.RequestedPlaybackPosition.TotalMilliseconds);});
        }catch(System.Runtime.InteropServices.COMException){system=null;}
    }
    private void EqChanged(object s,RoutedEventArgs e){if(!ready)return;library.Eq=EqOn.IsChecked==true;audio.Equalize();library.Save();DrawCurve();}
    private void RefreshPresets(){settingPreset=true;Preset.ItemsSource=new[]{"Ręcznie"}.Concat(defaults.Keys).Concat(library.Presets.Keys).ToArray();Preset.SelectedIndex=0;settingPreset=false;}
    private void PresetChanged(object s,SelectionChangedEventArgs e)
    {
        if(!ready||settingPreset||Preset.SelectedItem is not string name)return;
        if(defaults.TryGetValue(name,out var v)||library.Presets.TryGetValue(name,out v)){library.Gains=v.ToArray();library.Eq=true;EqOn.IsChecked=true;audio.Equalize();library.Save();DrawCurve();}
    }
    private void SavePreset(object s,RoutedEventArgs e){if(Prompt("Zapisz preset","Nazwa ustawienia") is {} name){if(defaults.ContainsKey(name)||name=="Ręcznie")name+=" (własny)";library.Presets[name]=library.Gains.ToArray();RefreshPresets();Preset.SelectedItem=name;library.Save();}}
    private void ResetEq(object s,RoutedEventArgs e){Preset.SelectedIndex=0;Preset.SelectedItem="Płasko";}
    private void EqSize(object s,SizeChangedEventArgs e){if(ready)DrawCurve();}
    private Point BandPoint(int i)=>new(12+(EqCanvas.ActualWidth-24)*i/5,8+(12-library.Gains[i])*(EqCanvas.ActualHeight-16)/24);
    private void DrawCurve()
    {
        if(EqCanvas.ActualWidth<30)return;
        EqCanvas.Children.Clear();var ink=(Brush)FindResource("Mint");double h=EqCanvas.ActualHeight;
        for(int i=0;i<6;i++){var pt=BandPoint(i);EqCanvas.Children.Add(new Line{X1=pt.X,X2=pt.X,Y1=6,Y2=h-6,Stroke=Brushes.DarkSlateGray,StrokeThickness=1});}
        var geometry=new StreamGeometry();using(var ctx=geometry.Open()){
            var prev=BandPoint(0);ctx.BeginFigure(prev,false,false);
            for(int i=1;i<6;i++){var p=BandPoint(i);double mid=(prev.X+p.X)/2;ctx.BezierTo(new(mid,prev.Y),new(mid,p.Y),p,true,false);prev=p;}
        }
        EqCanvas.Children.Add(new System.Windows.Shapes.Path{Data=geometry,Stroke=ink,StrokeThickness=3});
        for(int i=0;i<6;i++){var pt=BandPoint(i);var dot=new Ellipse{Width=12,Height=12,Fill=ink};Canvas.SetLeft(dot,pt.X-6);Canvas.SetTop(dot,pt.Y-6);EqCanvas.Children.Add(dot);}
        EqCanvas.Opacity=library.Eq?1:.5;
    }
    private void EqDown(object s,MouseButtonEventArgs e){if(!ready)return;dragged=Math.Clamp((int)Math.Round((e.GetPosition(EqCanvas).X-12)*5/(EqCanvas.ActualWidth-24)),0,5);EqCanvas.CaptureMouse();ChangeBand(e.GetPosition(EqCanvas).Y);}
    private void EqMove(object s,MouseEventArgs e){if(dragged>=0)ChangeBand(e.GetPosition(EqCanvas).Y);}
    private void ChangeBand(double y){library.Gains[dragged]=Math.Clamp(Math.Round(12-(y-8)*24/(EqCanvas.ActualHeight-16)),-12,12);library.Eq=true;EqOn.IsChecked=true;Preset.SelectedIndex=0;audio.Equalize();DrawCurve();}
    private void EqUp(object s,MouseButtonEventArgs e){if(dragged>=0){dragged=-1;EqCanvas.ReleaseMouseCapture();library.Save();}}
}