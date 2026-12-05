using System.Diagnostics;
using System.IO;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Controls.Primitives;
using System.Windows.Automation;
using System.Runtime.InteropServices;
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
    private Song? systemSong;
    private bool showHome = true;
    private SystemMediaTransportControls? system;
    private bool ready,seeking,settingPreset,updatingSeek;
    private int dragged=-1;
    private int lastAudibleVolume=75;
    private Point miniStart;
    private readonly Dictionary<string,double[]> defaults=new(){["Płasko"]=[0,0,0,0,0,0],["Bas"]=[6,4,1,0,-1,0],["Wokal"]=[-3,-2,2,4,3,0],["Hip-hop"]=[5,3,-2,1,-1,4]};
    public MainWindow(string[] args)
    {
        InitializeComponent(); Icon=(DrawingImage)FindResource("Mark");
        SourceInitialized += (_,_) => { int dark=1; DwmSetWindowAttribute(new WindowInteropHelper(this).Handle,20,ref dark,sizeof(int)); };
        audio=new(catalog,library,Dispatcher);audio.Changed+=Refresh;audio.Message+=s=>Status.Text=s;
        Volume.Value=library.Volume;EqOn.IsChecked=library.Eq;RefreshPresets();
        foreach(string hz in new[]{"60 Hz","150 Hz","400 Hz","1 kHz","2,4 kHz","15 kHz"})Bands.Children.Add(new TextBlock{Text=hz,HorizontalAlignment=HorizontalAlignment.Center,FontSize=12});
        AttachMenu(Results); AttachMenu(Tracks); ready=true;UpdateVolumeButton();
        Query.TextChanged += (_,_) => RunSearch.IsEnabled = Query.Text.Trim().Length > 0;
        RunSearch.IsEnabled = false;
        Seek.AddHandler(Mouse.LostMouseCaptureEvent, new MouseEventHandler((_,_)=>CommitSeek()), true);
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
            pair.Item1.Tag=pair.Item2==page?"active":null;
        if(page==PlayerPage)DrawCurve();
        if(page==SearchPage && showHome) Home();
        if(page!=SearchPage && page!=LibraryPage) audio.Preview(null);
    }
    private void PageClick(object s,RoutedEventArgs e){if(s==LibraryTab){ShowShelf();Go(LibraryPage);}else Go(s==SearchTab?SearchPage:PlayerPage);}
    private async void SearchClick(object s,RoutedEventArgs e)=>await Search();
    private async void QueryKey(object s,KeyEventArgs e){if(e.Key==Key.Enter){e.Handled=true;await Search();}}
    [DllImport("dwmapi.dll")]
    private static extern int DwmSetWindowAttribute(IntPtr hwnd, int attribute, ref int value, int size);

    private void Home()
    {
        showHome=true;
        SearchHeading.Text="Twoje playlisty"; SectionCount.Text="";
        Results.Visibility=Visibility.Collapsed;
        HomeLists.ItemsSource=library.Playlists;
        HomeLists.Items.Refresh();
        HomeLists.Visibility=library.Playlists.Count>0?Visibility.Visible:Visibility.Collapsed;
        HomeEmpty.Visibility=library.Playlists.Count==0?Visibility.Visible:Visibility.Collapsed;
    }
    private void ShowResults(List<Song> songs, string heading)
    {
        showHome=false; results=songs;
        SearchHeading.Text=heading; SectionCount.Text=songs.Count.ToString();
        HomeLists.Visibility=HomeEmpty.Visibility=Visibility.Collapsed;
        Results.ItemsSource=results; Results.Visibility=Visibility.Visible;
        if(SearchPage.IsVisible) audio.Preview(results.FirstOrDefault());
    }
    private async Task Search()
    {
        string q=Query.Text.Trim();
        search?.Cancel();
        if(q.Length==0){Home();Status.Text="";return;}
        if(Catalog.PlaylistId(q) is {} id){await Import(id);return;}
        using var run=CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        search=run; Status.Text="Szukam na SoundCloud…";
        try
        {
            var songs=await catalog.Search(q,run.Token);
            run.Token.ThrowIfCancellationRequested();
            ShowResults(songs,"Wyniki wyszukiwania");
            Status.Text=songs.Count==0?"Brak wyników dla „"+q+"”.":"";
        }
        catch(OperationCanceledException) when(run.IsCancellationRequested){}
        catch(Exception ex){if(!run.IsCancellationRequested) Status.Text=ex.Message;}
        finally{if(search==run)search=null;}
    }
    private void PlaySelected(ListBox list)
    {
        if(list.SelectedItem is not Song chosen)return;
        var owner=list==Tracks?detail:null;
        if(ReferenceEquals(audio.Current,chosen) && audio.Owner==owner){audio.Toggle();return;}
        if(list==Results)audio.Start(results,list.SelectedIndex,null);
        else if(detail!=null)audio.Start(detail.Songs,list.SelectedIndex,detail);
    }
    private static T? Parent<T>(DependencyObject? item) where T:DependencyObject
    {
        while(item!=null){
            if(item is T result)return result;
            item=item is Visual ? VisualTreeHelper.GetParent(item) : LogicalTreeHelper.GetParent(item);
        }
        return null;
    }
    private void CandidateChanged(object s,SelectionChangedEventArgs e)
    {
        if(ready && s is ListBox { IsVisible:true, SelectedItem:Song song })audio.Preview(song);
    }
    private void PlayRow(object s,MouseButtonEventArgs e)
    {
        if(e.OriginalSource is DependencyObject from && Parent<ButtonBase>(from)==null && Parent<ListBoxItem>(from)!=null)
            PlaySelected((ListBox)s);
    }
    private void RowKey(object s,KeyEventArgs e)
    {
        if(e.Key==Key.Enter && Parent<ButtonBase>(e.OriginalSource as DependencyObject)==null){PlaySelected((ListBox)s);e.Handled=true;}
    }
    private void RowPlayClick(object sender,RoutedEventArgs e)
    {
        if(sender is Button { DataContext:Song song } button && Parent<ListBox>(button) is {} list)
        { list.SelectedItem=song; PlaySelected(list); e.Handled=true; }
    }
    private void RowMenuClick(object sender,RoutedEventArgs e)
    {
        if(sender is not Button {DataContext:Song song} button || Parent<ListBox>(button) is not {} list)return;
        list.SelectedItem=song;
        var menu=new ContextMenu{PlacementTarget=button,Placement=PlacementMode.Bottom};
        FillMenu(menu,list,song);menu.IsOpen=true;e.Handled=true;
    }
    private void AttachMenu(ListBox list)
    {
        list.PreviewMouseRightButtonDown+=(_,e)=>{if(Parent<ListBoxItem>(e.OriginalSource as DependencyObject) is {} row)row.IsSelected=true;};
        list.ContextMenu=new ContextMenu();
        list.ContextMenu.Items.Add(new MenuItem{Header="Odtwórz"});
        list.ContextMenuOpening+=(_,e)=>{
            if(list.SelectedItem is not Song song){e.Handled=true;return;}
            FillMenu(list.ContextMenu,list,song);
        };
    }
    private void FillMenu(ContextMenu menu,ListBox list,Song song)
    {
        menu.Items.Clear();
        void Item(string label,Action action,bool enabled=true){
            var entry=new MenuItem{Header=label,IsEnabled=enabled};entry.Click+=(_,_)=>action();menu.Items.Add(entry);
        }
        Item(ReferenceEquals(audio.Current,song)&&audio.Wanted?"Wstrzymaj":"Odtwórz",()=>PlaySelected(list));
        Item("Dodaj do playlisty",()=>ChooseList(song,list.ItemContainerGenerator.ContainerFromItem(song) as UIElement ?? list));
        if(list!=Tracks || detail is not {} playlist)return;
        int pos=playlist.Songs.IndexOf(song);
        Item("Przesuń wyżej",()=>MoveSong(song,-1),pos>0);
        Item("Przesuń niżej",()=>MoveSong(song,1),pos>=0 && pos+1<playlist.Songs.Count);
        Item("Usuń z playlisty",()=>{playlist.Songs.Remove(song);audio.Sync(playlist);SaveDetail();});
    }
    private void WindowKeys(object s,KeyEventArgs e)
    {
        if(e.Key==Key.F && Keyboard.Modifiers==ModifierKeys.Control){Go(SearchPage);Query.Focus();Query.SelectAll();e.Handled=true;return;}
        if(e.Key!=Key.Space || Keyboard.Modifiers!=ModifierKeys.None)return;
        var target=e.OriginalSource as DependencyObject;
        if(Parent<TextBox>(target)!=null||Parent<ButtonBase>(target)!=null||Parent<ComboBox>(target)!=null||Parent<Slider>(target)!=null)return;
        if(audio.Current!=null){audio.Toggle();e.Handled=true;}
    }
    private void MoveSong(Song song,int step){if(detail==null)return;int n=detail.Songs.IndexOf(song),to=n+step;if(n<0||to<0||to>=detail.Songs.Count)return;detail.Songs.RemoveAt(n);detail.Songs.Insert(to,song);audio.Sync(detail);SaveDetail();Tracks.SelectedIndex=to;}
    private void ShowShelf()
    {
        detail=null;ShelfEmpty.Visibility=library.Playlists.Count==0?Visibility.Visible:Visibility.Collapsed;LibraryTitle.Text="Biblioteka";Shelf.Visibility=ShelfTools.Visibility=Visibility.Visible;
        Detail.Visibility=DetailTools.Visibility=Visibility.Collapsed;Shelf.ItemsSource=library.Playlists;Shelf.Items.Refresh();
    }
    private void ShowList(Playlist p)
    {
        detail=p;Go(LibraryPage);ShelfEmpty.Visibility=Visibility.Collapsed;
        NoTracks.Visibility=p.Songs.Count==0?Visibility.Visible:Visibility.Collapsed;
        Shuffle.IsEnabled=p.Songs.Count>1;audio.Preview(p.Songs.FirstOrDefault());LibraryTitle.Text=p.Name;Shelf.Visibility=ShelfTools.Visibility=Visibility.Collapsed;
        Detail.Visibility=DetailTools.Visibility=Visibility.Visible;Tracks.ItemsSource=p.Songs;Tracks.Items.Refresh();
        Shuffle.IsChecked=p.Shuffle;Misses.ItemsSource=p.Missing;Misses.Items.Refresh();
        MissPanel.Visibility=p.Missing.Count>0?Visibility.Visible:Visibility.Collapsed;MissPanel.Header="Bez dopasowania ("+p.Missing.Count+")";
    }
    private void SaveDetail()
    {
        library.Save();
        if(LibraryPage.IsVisible){if(detail!=null)ShowList(detail);else ShowShelf();}
        else if(SearchPage.IsVisible && showHome)Home();
    }
    private void BackShelf(object s,RoutedEventArgs e)=>ShowShelf();
    private void PlaylistClick(object s,RoutedEventArgs e){if(s is Button {DataContext:Playlist p}){ShowList(p);e.Handled=true;}}
    private void ShelfKey(object s,KeyEventArgs e){if(e.Key==Key.Enter && s is ListBox {SelectedItem:Playlist p}){e.Handled=true;ShowList(p);}}
    private void NewList(object s,RoutedEventArgs e){if(Prompt("Nowa playlista","Nazwa playlisty") is {} name){var p=new Playlist{Name=name};library.Playlists.Add(p);library.Save();ShowList(p);}}
    private void RenameList(object s,RoutedEventArgs e){if(detail!=null&&Prompt("Zmień nazwę","Nazwa playlisty",detail.Name) is {} name){detail.Name=name;SaveDetail();}}
    private void ShuffleChanged(object s,RoutedEventArgs e){if(detail==null)return;detail.Shuffle=Shuffle.IsChecked==true;audio.Reorder(detail);library.Save();}
    private void Add(Song song,Playlist p)
    {
        if(p.Songs.Any(t=>t.Key==song.Key)){Status.Text="Utwór jest już na tej playliście.";return;}
        p.Songs.Add(new Song{Name=song.Name,Artist=song.Artist,Image=song.Image,Id=song.Id,FilePath=song.FilePath});audio.Sync(p);SaveDetail();Status.Text="Dodano do "+p.Name;
    }
    private void SaveCurrent(object s,RoutedEventArgs e){if(audio.Current is {} song && detail!=null)Add(song,detail);}
    private void AddCurrent(object s,RoutedEventArgs e){if(audio.Current is {} song)ChooseList(song,AddCurrentButton);}
    private void ChooseList(Song song,UIElement anchor)
    {
        var menu=new ContextMenu{PlacementTarget=anchor,Placement=PlacementMode.Bottom};
        foreach(var p in library.Playlists){var item=new MenuItem{Header=p.Name};item.Click+=(_,_)=>Add(song,p);menu.Items.Add(item);}
        var create=new MenuItem{Header="＋ Nowa playlista"};create.Click+=(_,_)=>{if(Prompt("Nowa playlista","Nazwa playlisty") is {} n){var p=new Playlist{Name=n};library.Playlists.Add(p);Add(song,p);}};menu.Items.Add(create);
        menu.IsOpen=true;
    }
    private void OpenFiles(object s,RoutedEventArgs e)
    {
        var d=new OpenFileDialog{Multiselect=true,Filter="Pliki audio|*.mp3;*.wav;*.flac;*.ogg;*.opus;*.m4a;*.aac;*.wma;*.aiff|Wszystkie pliki|*.*"};
        if(d.ShowDialog(this)==true)LoadFiles(d.FileNames);
    }
    private void LoadFiles(IEnumerable<string> paths)
    {
        try{var songs=paths.Where(File.Exists).Select(Library.Local).ToList();if(songs.Count==0)return;search?.Cancel();ShowResults(songs,"Pliki z komputera");Go(SearchPage);audio.Start(songs,0,null);}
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
        finally{import=null;run.Dispose();CancelImport.Visibility=Visibility.Collapsed;if(detail!=null && LibraryPage.IsVisible)ShowList(detail);}
    }
    private void StopImport(object s,RoutedEventArgs e)=>import?.Cancel();
    private void OpenOriginal(object s,MouseButtonEventArgs e){if(Misses.SelectedItem is Missing m && System.Text.RegularExpressions.Regex.IsMatch(m.Id,"^[a-zA-Z0-9]{22}$"))Process.Start(new ProcessStartInfo("https://open.spotify.com/track/"+m.Id){UseShellExecute=true});}
    private string? Prompt(string title,string hint,string value="")
    {
        var win=new Window{Owner=this,Title=title,Width=400,Height=176,WindowStartupLocation=WindowStartupLocation.CenterOwner,ResizeMode=ResizeMode.NoResize,Foreground=Foreground,Background=Background};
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
        TransportIcon.Data=(Geometry)FindResource(audio.Wanted?"PauseIcon":"PlayIcon");
        string action=audio.Wanted?"Wstrzymaj":"Odtwórz";
        Toggle.ToolTip=action;AutomationProperties.SetName(Toggle,action);
        AutomationProperties.SetItemStatus(Toggle,audio.Playing?"Odtwarzanie":audio.Wanted?"Łączenie":song==null?"":"Wstrzymano");
        Toggle.IsEnabled=AddCurrentButton.IsEnabled=SaveCurrentButton.IsEnabled=song!=null;
        Prev.IsEnabled=audio.CanPrev; Next.IsEnabled=audio.CanNext;
        if(system!=null){
            system.IsPlayEnabled=system.IsPauseEnabled=song!=null;system.IsNextEnabled=audio.CanNext;system.IsPreviousEnabled=audio.CanPrev;
            system.PlaybackStatus=audio.Playing?MediaPlaybackStatus.Playing:audio.Wanted?MediaPlaybackStatus.Changing:song!=null?MediaPlaybackStatus.Paused:MediaPlaybackStatus.Stopped;
            if(song!=null && systemSong!=song){
                var d=system.DisplayUpdater;
                d.Type=MediaPlaybackType.Music;d.MusicProperties.Title=song.Name;d.MusicProperties.Artist=song.Artist;
                if(artKey!=Catalog.CoverUrl(song.Image))d.Thumbnail=null;
                d.Update();systemSong=song;
            }
        }
        var image=song==null?null:Catalog.CoverUrl(song.Image);
        if(artKey!=image){artKey=image;LoadArt(image);}
        Tick();UpdateTimer();
    }
    private void UpdateTimer(){if(ready && audio.Playing && WindowState!=WindowState.Minimized)timer.Start();else timer.Stop();}
    private async void LoadArt(string? source)
    {
        cover?.Cancel();Artwork.Source=MiniArt.Source=null;
        if(string.IsNullOrEmpty(source))return;
        using var run=CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        cover=run;
        try{
            var path=await Covers.FileFor(source,run.Token);
            if(path==null||run.IsCancellationRequested)return;
            var bitmap=await Task.Run(()=>{
                using var stream=File.OpenRead(path);
                var img=new BitmapImage();img.BeginInit();img.StreamSource=stream;img.CacheOption=BitmapCacheOption.OnLoad;
                img.DecodePixelWidth=176;img.EndInit();img.Freeze();return img;
            },run.Token);
            run.Token.ThrowIfCancellationRequested();
            Artwork.Source=MiniArt.Source=bitmap;
            if(system!=null){
                var file=await Windows.Storage.StorageFile.GetFileFromPathAsync(path);
                if(run.IsCancellationRequested)return;
                system.DisplayUpdater.Thumbnail=RandomAccessStreamReference.CreateFromFile(file);
                system.DisplayUpdater.Update();
            }
        }catch(Exception ex) when(ex is IOException or NotSupportedException or FormatException or OperationCanceledException
            or System.Net.Http.HttpRequestException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException){}
        finally{if(cover==run)cover=null;}
    }
    private void Tick()
    {
        long duration=audio.Duration,pos=audio.Position;Seek.IsEnabled=audio.Seekable;
        if(!seeking){updatingSeek=true;try{Seek.Value=duration>0?1000d*pos/duration:0;}finally{updatingSeek=false;}}
        SetClock(pos,duration);
    }
    private void SetClock(long ms,long duration) => Clock.Text=$"{ms/60000}:{ms/1000%60:00} / {duration/60000}:{duration/1000%60:00}";
    private void SeekToSlider()
    {
        if(!audio.Seekable)return;
        long ms=(long)(Seek.Value*audio.Duration/1000);
        audio.Seek(ms); SetClock(ms,audio.Duration);
    }
    private void NextSong(object s,RoutedEventArgs e)=>audio.Skip(1);
    private void Previous(object s,RoutedEventArgs e)=>audio.Skip(-1);
    private void TogglePlay(object s,RoutedEventArgs e)=>audio.Toggle();
    private void MiniDown(object s,MouseButtonEventArgs e){miniStart=e.GetPosition(Mini);Mini.CaptureMouse();}
    private void MiniUp(object s,MouseButtonEventArgs e){if(!Mini.IsMouseCaptured)return;var dx=e.GetPosition(Mini).X-miniStart.X;Mini.ReleaseMouseCapture();if(Math.Abs(dx)>40)audio.Skip(dx<0?1:-1);else Go(PlayerPage);}
    private void ToggleMute(object s,RoutedEventArgs e)=>Volume.Value=library.Volume>0?0:lastAudibleVolume;
    private void VolumeChanged(object s,RoutedPropertyChangedEventArgs<double> e)
    {
        if(!ready)return;
        audio.SetVolume((int)Math.Round(e.NewValue));UpdateVolumeButton();
    }
    private void UpdateVolumeButton()
    {
        bool audible=library.Volume>0;
        if(audible)lastAudibleVolume=library.Volume;
        string action=audible?"Wycisz":"Włącz dźwięk";
        Mute.ToolTip=action;AutomationProperties.SetName(Mute,action);
        SpeakerGlyph.Data=(Geometry)FindResource(audible?"VolumeIcon":"SilentIcon");
    }
    private void SeekDown(object s,MouseButtonEventArgs e)=>seeking=true;
    private void SeekUp(object s,MouseButtonEventArgs e)=>CommitSeek();
    private void CommitSeek(){if(seeking){seeking=false;SeekToSlider();}}
    private void SeekChanged(object s,RoutedPropertyChangedEventArgs<double> e)
    {
        if(ready && !seeking && !updatingSeek)SeekToSlider();
    }
    private void SetupSystem()
    {
        try{
            system=SystemMediaTransportControlsInterop.GetForWindow(new WindowInteropHelper(this).Handle);
            system.IsEnabled=true;system.ButtonPressed+=(_,e)=>Dispatcher.InvokeAsync(()=>{
                if(!ready)return;
                switch(e.Button){case SystemMediaTransportControlsButton.Next:audio.Skip(1);break;case SystemMediaTransportControlsButton.Previous:audio.Skip(-1);break;
                    case SystemMediaTransportControlsButton.Play:audio.SetPlaying(true);break;case SystemMediaTransportControlsButton.Pause:audio.SetPlaying(false);break;}
            });
            system.PlaybackPositionChangeRequested+=(_,e)=>Dispatcher.InvokeAsync(()=>{if(ready)audio.Seek((long)e.RequestedPlaybackPosition.TotalMilliseconds);});
        }catch(System.Runtime.InteropServices.COMException){system=null;}
    }
    private void EqChanged(object s,RoutedEventArgs e){if(!ready)return;library.Eq=EqOn.IsChecked==true;audio.Equalize();library.Save();DrawCurve();}
    private void RefreshPresets()
    {
        settingPreset=true;
        Preset.ItemsSource=new[]{"Ręcznie"}.Concat(defaults.Keys).Concat(library.Presets.Keys).ToArray();
        Preset.SelectedItem=library.Presets.Concat(defaults).FirstOrDefault(p=>p.Value.SequenceEqual(library.Gains)).Key??"Ręcznie";
        settingPreset=false;
    }
    private void PresetChanged(object s,SelectionChangedEventArgs e)
    {
        if(!ready||settingPreset||Preset.SelectedItem is not string name)return;
        if(defaults.TryGetValue(name,out var v)||library.Presets.TryGetValue(name,out v)){library.Gains=v.ToArray();library.Eq=true;EqOn.IsChecked=true;audio.Equalize();library.Save();DrawCurve();}
    }
    private void SavePreset(object s,RoutedEventArgs e){if(Prompt("Zapisz preset","Nazwa ustawienia") is {} name){if(defaults.ContainsKey(name)||name=="Ręcznie")name+=" (własny)";library.Presets[name]=library.Gains.ToArray();RefreshPresets();Preset.SelectedItem=name;library.Save();}}
    private void ResetEq(object s,RoutedEventArgs e){Preset.SelectedIndex=0;Preset.SelectedItem="Płasko";}
    private void EqSize(object s,SizeChangedEventArgs e){if(ready)DrawCurve();}
    private Point BandPoint(int i)=>new(EqCanvas.ActualWidth*(i+.5)/6,8+(12-library.Gains[i])*(EqCanvas.ActualHeight-16)/24);
    private void DrawCurve()
    {
        if(EqCanvas.ActualWidth<30)return;
        EqCanvas.Children.Clear();var ink=(Brush)FindResource("Mint");double h=EqCanvas.ActualHeight;
        var grid=(Brush)FindResource("Line");
        EqCanvas.Children.Add(new Line{X1=0,X2=EqCanvas.ActualWidth,Y1=h/2,Y2=h/2,Stroke=grid});
        for(int i=0;i<6;i++){var pt=BandPoint(i);EqCanvas.Children.Add(new Line{X1=pt.X,X2=pt.X,Y1=6,Y2=h-6,Stroke=grid,StrokeThickness=1});}
        var geometry=new StreamGeometry();using(var ctx=geometry.Open()){
            var prev=BandPoint(0);ctx.BeginFigure(prev,false,false);
            for(int i=1;i<6;i++){var p=BandPoint(i);double mid=(prev.X+p.X)/2;ctx.BezierTo(new(mid,prev.Y),new(mid,p.Y),p,true,false);prev=p;}
        }
        var fill=PathGeometry.CreateFromGeometry(geometry).Clone();
        var area=fill.Figures[0];area.IsFilled=true;area.IsClosed=true;
        area.Segments.Add(new LineSegment(new(BandPoint(5).X,h),false));
        area.Segments.Add(new LineSegment(new(BandPoint(0).X,h),false));
        EqCanvas.Children.Add(new System.Windows.Shapes.Path{Data=fill,Fill=(Brush)FindResource("EqualizerFill")});
        EqCanvas.Children.Add(new System.Windows.Shapes.Path{Data=geometry,Stroke=ink,StrokeThickness=3});
        for(int i=0;i<6;i++){var pt=BandPoint(i);var dot=new Ellipse{Width=12,Height=12,Fill=ink,Stroke=grid,StrokeThickness=1.5};Canvas.SetLeft(dot,pt.X-6);Canvas.SetTop(dot,pt.Y-6);EqCanvas.Children.Add(dot);}
        EqCanvas.Opacity=library.Eq?1:.5;
    }
    private void EqDown(object s,MouseButtonEventArgs e){if(!ready)return;dragged=Math.Clamp((int)Math.Round(e.GetPosition(EqCanvas).X*6/Math.Max(1,EqCanvas.ActualWidth)-.5),0,5);EqCanvas.CaptureMouse();ChangeBand(e.GetPosition(EqCanvas).Y);}
    private void EqMove(object s,MouseEventArgs e){if(dragged>=0)ChangeBand(e.GetPosition(EqCanvas).Y);}
    private void ChangeBand(double y)
    {
        double gain=Math.Clamp(Math.Round(12-(y-8)*24/(EqCanvas.ActualHeight-16)),-12,12);
        if(library.Eq && library.Gains[dragged]==gain)return;
        library.Gains[dragged]=gain;library.Eq=true;EqOn.IsChecked=true;Preset.SelectedIndex=0;audio.Equalize();DrawCurve();
    }
    private void EqUp(object s,MouseButtonEventArgs e){if(EqCanvas.IsMouseCaptured)EqCanvas.ReleaseMouseCapture();}
    private void EqLost(object s,MouseEventArgs e){if(dragged>=0){dragged=-1;library.Save();}}
}
