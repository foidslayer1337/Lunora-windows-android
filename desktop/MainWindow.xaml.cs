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
    private readonly Discovery discovery;
    private readonly Playback audio;
    private readonly DiscordPresence discord = new();
    private readonly DispatcherTimer timer=new(){Interval=TimeSpan.FromMilliseconds(450)};
    private readonly CancellationTokenSource life=new();
    private CancellationTokenSource? search,import,cover;
    private CancellationTokenSource? feedRun, durationRun, statCover;
    private readonly DispatcherTimer durationTimer = new() { Interval = TimeSpan.FromMilliseconds(240) };
    private readonly Dictionary<string, DateTime> durationRetry = [];
    private string? statImage;
    private long lastStatSecond = -1;
    private Playlist? detail;
    private List<Song> results=[];
    private string? artKey;
    private Song? systemSong;
    private bool showHome = true;
    private SystemMediaTransportControls? system;
    private bool ready,seeking,updatingSeek;
    private int dragged=-1, selectedBand;
    private static readonly string[] StudioNames = ["31 Hz","63 Hz","125 Hz","250 Hz","500 Hz","1 kHz","2 kHz","4 kHz","8 kHz","16 kHz"];
    private string[] BandNames => library.Studio ? StudioNames : ClassicNames;
    private double RangeDb => library.Studio ? 20 : 12;
    private Dictionary<string,double[]> Custom => library.Studio ? library.StudioPresets : library.Presets;
    private readonly Dictionary<string,double[]> studioDefaults = new()
        { ["Wzorzec C"]=AudioProfile.Reference(), ["Płasko"]=new double[10] };
    private Dictionary<string,double[]> BuiltIn => library.Studio ? studioDefaults : defaults;
    private static readonly string[] ClassicNames = ["60 Hz","150 Hz","400 Hz","1 kHz","2,4 kHz","15 kHz"];
    private int lastAudibleVolume=75;
    private Point miniStart;
    private double[] lights = Glass.Field();
    private readonly DispatcherTimer lookTimer = new() { Interval = TimeSpan.FromMilliseconds(400) };
    private readonly DispatcherTimer toastTimer = new() { Interval = TimeSpan.FromSeconds(9) };
    private readonly DispatcherTimer restTimer = new() { Interval = TimeSpan.FromSeconds(3) };
    private CancellationTokenSource? posterRun;
    private WindowState windowed;
    private bool full, dressing;
    private Point pointer;
    private readonly Dictionary<string,double[]> defaults=new(){["Płasko"]=[0,0,0,0,0,0],["Bas"]=[6,4,1,0,-1,0],["Wokal"]=[-3,-2,2,4,3,0],["Hip-hop"]=[5,3,-2,1,-1,4],["Pełnia"]=[3,2,0,-1,0,1]};
    public MainWindow(string[] args)
    {
        InitializeComponent(); Icon=(DrawingImage)FindResource("Mark");
        SetupGlass();
        discovery = new Discovery(catalog);
        audio=new(catalog,library,Dispatcher);audio.Changed+=Refresh;audio.Message+=s=>Status.Text=s;
        if (library.Restored) Status.Text = "Przywrócono playlisty z kopii zapasowej.";
        if (library.Gains.Length != 6) library.Gains = new double[6];
        if (library.StudioGains is not {Length:10}) library.StudioGains = AudioProfile.Reference();
        NormalizeVolume.IsChecked = library.Normalize;
        DataSaver.IsChecked = library.DataSaver;
        DiscordId.Text = library.DiscordId;
        ShareDiscord.IsChecked = library.DiscordEnabled;
        DiscordStatus.Text = "Udostępnianie wyłączone";
        ShowQuality();
        Volume.Value=library.Volume;EqOn.IsChecked=library.Eq;ShowMode();
        AttachMenu(Results); AttachMenu(Tracks); ready=true;UpdateVolumeButton();
        Query.TextChanged += (_,_) => {
            RunSearch.IsEnabled = Query.Text.Trim().Length > 0;
            if (Query.Text.Length == 0 && (!showHome || search != null)) BackHome(this,new RoutedEventArgs());
        };
        Tracks.AddHandler(ScrollViewer.ScrollChangedEvent, new ScrollChangedEventHandler((_,_)=>ScheduleDurations()));
        durationTimer.Tick += (_,_) => LoadDurations();
        RunSearch.IsEnabled = false;
        Seek.AddHandler(Mouse.LostMouseCaptureEvent, new MouseEventHandler((_,_)=>CommitSeek()), true);
        timer.Tick+=(_,_)=>Tick();Loaded+=(_,_)=>{SetupSystem();Refresh();if(args.Length>0)LoadFiles(args);if(showHome)Go(SearchPage);};
        StateChanged+=(_,_)=>{UpdateTimer();if(StatsPage.IsVisible)ShowStats();};
        Closing+=(_,_)=>{life.Cancel();lookTimer.Stop();toastTimer.Stop();restTimer.Stop();durationTimer.Stop();timer.Stop();if(system!=null)system.IsEnabled=false;ready=false;discord.Dispose();audio.Dispose();library.Save();};
    }
    private void Go(FrameworkElement page)
    {
        SearchPage.Visibility=page==SearchPage?Visibility.Visible:Visibility.Collapsed;
        LibraryPage.Visibility=page==LibraryPage?Visibility.Visible:Visibility.Collapsed;
        PlayerPage.Visibility=page==PlayerPage?Visibility.Visible:Visibility.Collapsed;
        StatsPage.Visibility=page==StatsPage?Visibility.Visible:Visibility.Collapsed;
        SettingsPage.Visibility=page==SettingsPage?Visibility.Visible:Visibility.Collapsed;
        if (page != SearchPage) feedRun?.Cancel();
        if (page != LibraryPage) { durationRun?.Cancel(); durationTimer.Stop(); }
        if (page == StatsPage) ShowStats();
        else { statCover?.Cancel(); statImage=null; StatArt.Background=null; }
        foreach(var pair in new[]{(SearchTab,(FrameworkElement)SearchPage),(LibraryTab,(FrameworkElement)LibraryPage),(PlayerTab,(FrameworkElement)PlayerPage),(StatsTab,(FrameworkElement)StatsPage),(SettingsTab,(FrameworkElement)SettingsPage)})
            pair.Item1.Tag=pair.Item2==page?"active":null;
        if(page==PlayerPage)DrawCurve();
        if(page==SearchPage && showHome) Home();
        if(page!=SearchPage && page!=LibraryPage) audio.Preview(null);
    }
    private void PageClick(object s,RoutedEventArgs e){if(s==LibraryTab){ShowShelf();Go(LibraryPage);}else Go(s==SearchTab?SearchPage:s==StatsTab?StatsPage:s==SettingsTab?SettingsPage:PlayerPage);}
    private async void SearchClick(object s,RoutedEventArgs e)=>await Search();
    private async void QueryKey(object s,KeyEventArgs e){if(e.Key==Key.Enter){e.Handled=true;await Search();}}

    private void SetupGlass()
    {
        ToastLens.Watch(Scene);
        DockLens.Watch(Scene);
        Room.SizeChanged += (_,_) => { AlignFade(); if (CinemaPage.IsVisible) SizePoster(); };
        SourceInitialized += (_,_) => Dress();
        lookTimer.Tick += (_,_) => { lookTimer.Stop(); library.Save(); };
        toastTimer.Tick += (_,_) => { toastTimer.Stop(); Toast.Visibility = Visibility.Collapsed; };
        restTimer.Tick += (_,_) => { restTimer.Stop(); if (CinemaPage.IsVisible && audio.Wanted) ShowDock(false); };
        // Messages float above the player and leave on their own. Progress stays until it is done.
        SetBinding(NoteProperty, new System.Windows.Data.Binding("Text") { Source = Status });
        CancelImport.IsVisibleChanged += (_,_) => ShowToast();
        ShowLook();
        Dress();
    }
    private static readonly DependencyProperty NoteProperty = DependencyProperty.Register("Note", typeof(string), typeof(MainWindow),
        new PropertyMetadata("", (window,_) => ((MainWindow)window).ShowToast()));
    private void ShowToast()
    {
        toastTimer.Stop();
        Toast.Visibility = Status.Text.Length > 0 || import != null ? Visibility.Visible : Visibility.Collapsed;
        if (Status.Text.Length > 0 && import == null && !Status.Text.EndsWith('…')) toastTimer.Start();
    }
    /// <summary>Apply the colour and glass settings.</summary>
    private void Dress()
    {
        var look = library.Look;
        var backdrop = Glass.Backdrop(look.Auto ? lights : Glass.Field(look.Tint), look);
        Glass.Paint(Application.Current.Resources, look);
        Ambient.ImageSource = FadeLight.ImageSource = backdrop;
        DockLens.Paint(backdrop, look.Glass/100d);
        ToastLens.Paint(backdrop, look.Glass/100d);
        var top = new byte[3];
        backdrop.CopyPixels(new Int32Rect(backdrop.PixelWidth/2,0,1,1), top, 3, 0);
        Glass.Caption(this, Color.FromRgb(top[0],top[1],top[2]));
        if (PlayerPage.IsVisible) DrawCurve();
    }
    private void AlignFade()
    {
        if (Room.ActualWidth < 1 || Fade.ActualWidth < 1) return;
        FadeLight.Viewbox = Lens.Slice(Fade.TranslatePoint(new Point(), Room), Fade.ActualWidth, Fade.ActualHeight, Room);
        DockLens.Align();
        ToastLens.Align();
    }
    private void ShowLook()
    {
        dressing = true;
        var look = library.Look;
        LookAuto.IsChecked = look.Auto;
        foreach (var (slider, label, value) in new[] { (LookAccent,LookAccentValue,look.Accent), (LookTint,LookTintValue,look.Tint),
            (LookColour,LookColourValue,look.Colour), (LookLight,LookLightValue,look.Light), (LookGlass,LookGlassValue,look.Glass) })
        {
            slider.Value = value;
            label.Text = slider.Maximum > 100 ? value + "°" : value + "%";
        }
        dressing = false;
    }
    private void LookSlid(object sender, RoutedPropertyChangedEventArgs<double> e)
    {
        if (dressing || !ready) return;
        var look = library.Look;
        int value = (int)Math.Round(e.NewValue);
        if (sender == LookAccent) look.Accent = value;
        else if (sender == LookTint) { look.Tint = value; look.Auto = false; }
        else if (sender == LookColour) look.Colour = value;
        else if (sender == LookLight) look.Light = value;
        else look.Glass = value;
        LookChanged();
    }
    private void LookAutoChanged(object sender, RoutedEventArgs e)
    {
        if (dressing || !ready) return;
        library.Look.Auto = LookAuto.IsChecked == true;
        LookChanged();
    }
    private void ResetLook(object sender, RoutedEventArgs e) { library.Look = new(); LookChanged(); }
    private void LookChanged()
    {
        ShowLook();
        Dress();
        // Dragging fires many times a second. One write after it is enough.
        lookTimer.Stop(); lookTimer.Start();
    }

    private void SetFull(bool on)
    {
        if (full == on) return;
        full = on;
        if (on)
        {
            windowed = WindowState;
            WindowStyle = WindowStyle.None;
            ResizeMode = ResizeMode.NoResize;
            // A maximized window has to be restored first, or it keeps clear of the taskbar.
            WindowState = WindowState.Normal;
            WindowState = WindowState.Maximized;
        }
        else
        {
            WindowStyle = WindowStyle.SingleBorderWindow;
            ResizeMode = ResizeMode.CanResize;
            WindowState = windowed;
        }
    }
    private void CinemaClick(object sender, RoutedEventArgs e) => ShowCinema(CinemaPage.Visibility != Visibility.Visible);
    /// <summary>Swap the pages for a large cover with the player, or bring them back.</summary>
    private void ShowCinema(bool on)
    {
        SetFull(on);
        CinemaPage.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        Pages.Visibility = Side.Visibility = Fade.Visibility = on ? Visibility.Collapsed : Visibility.Visible;
        DockArea.Margin = on ? new Thickness(24,0,24,28) : new Thickness(240,0,16,14);
        DockArea.MaxWidth = on ? 820 : 980;
        ShowDock(true);
        if (on) { SizePoster(); restTimer.Start(); }
        LoadPoster();
    }
    private void SizePoster()
    {
        Poster.Width = Poster.Height = Math.Clamp(Room.ActualHeight*.5, 200, 620);
    }
    private void ShowDock(bool on)
    {
        restTimer.Stop();
        DockArea.Visibility = on ? Visibility.Visible : Visibility.Collapsed;
        Mouse.OverrideCursor = on ? null : Cursors.None;
    }
    private void PointerMoved(object sender, MouseEventArgs e)
    {
        // WPF repeats the last position after a layout pass, so only a real move counts.
        var at = e.GetPosition(this);
        if (!CinemaPage.IsVisible || (at - pointer).Length < 2) return;
        pointer = at;
        ShowDock(true);
        restTimer.Start();
    }
    private async void LoadPoster()
    {
        posterRun?.Cancel();
        PosterArt.Background = null;
        var song = audio.Current;
        CinemaTitle.Text = song?.Name ?? "Wybierz utwór";
        CinemaArtist.Text = song?.Artist ?? "";
        // The large picture is only kept while it is on screen.
        if (!CinemaPage.IsVisible || string.IsNullOrEmpty(song?.Image)) return;
        using var run = CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        posterRun = run;
        try
        {
            var file = await Covers.FileFor(Catalog.CoverUrl(song.Image,"t500x500"),run.Token);
            if (file == null) return;
            var art = await Covers.Work(() => Covers.Decode(file,620), run.Token);
            if (!run.IsCancellationRequested) PosterArt.Background = new ImageBrush(art) { Stretch = Stretch.UniformToFill };
        }
        catch (Exception ex) when (ex is IOException or NotSupportedException or FormatException or OperationCanceledException
            or System.Net.Http.HttpRequestException or UnauthorizedAccessException or COMException) { }
        finally { if (posterRun == run) posterRun = null; }
    }

    private void StartLibraryClick(object sender, RoutedEventArgs e)
    {
        if (library.Playlists.Count == 0) NewList(sender,e);
        else { ShowShelf(); Go(LibraryPage); }
    }

    private void BackHome(object sender, RoutedEventArgs e)
    {
        search?.Cancel();
        if (Query.Text.Length > 0) { Query.Clear(); return; }
        Status.Text="";
        Home();
    }

    private void RefreshFeed(object sender, RoutedEventArgs e) => Home(true);

    private void RenderFeed(Discovery.Feed feed)
    {
        results = feed.Songs;
        Results.ItemsSource = results;
        Results.Visibility = Visibility.Visible;
        FeedNote.Text = feed.Note;
        SectionCount.Text = results.Count.ToString();
    }

    private async void Home(bool manual=false)
    {
        feedRun?.Cancel();
        showHome = true;
        SearchHeading.Text = "Dla Ciebie";
        FeedBack.Visibility = Visibility.Collapsed;
        FeedNote.Visibility = Visibility.Visible;
        SectionCount.Text = FeedNote.Text = "";
        Results.Visibility = Visibility.Collapsed;
        var saved = library.Playlists.SelectMany(p => p.Songs).DistinctBy(s => s.Key).ToList();
        HomeEmpty.Visibility = saved.Count == 0 ? Visibility.Visible : Visibility.Collapsed;
        StartLibrary.Content = library.Playlists.Count > 0 ? "Biblioteka" : "Utwórz playlistę";
        FeedRefresh.Visibility = saved.Count > 0 ? Visibility.Visible : Visibility.Collapsed;
        FeedRefresh.IsEnabled = true;
        if (saved.Count == 0 || !SearchPage.IsVisible) return;
        string profile = Discovery.Profile(saved);
        var cached = Discovery.Read(profile);
        if (cached != null)
        {
            RenderFeed(cached);
            if (!manual && DateTime.UtcNow - cached.Created < TimeSpan.FromHours(24)) return;
        }
        if (import != null) { FeedNote.Text="Polecenia będą dostępne po imporcie."; return; }
        using var run = CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        feedRun = run;
        FeedRefresh.IsEnabled = false;
        FeedNote.Text = "Dobieram utwory z Twoich playlist…";
        try
        {
            if (!manual) await Task.Delay(350,run.Token);
            int turn = cached == null ? DateOnly.FromDateTime(DateTime.Today).DayNumber : cached.Turn + 1;
            var feed = await discovery.Build(saved,profile,turn,run.Token);
            run.Token.ThrowIfCancellationRequested();
            if (feed.Songs.Count == 0) FeedNote.Text = "Brak nowych propozycji. Spróbuj odświeżyć później.";
            else { Discovery.Save(feed); RenderFeed(feed); }
        }
        catch (OperationCanceledException) when (run.IsCancellationRequested) { }
        catch (Exception)
        {
            if (!run.IsCancellationRequested)
                FeedNote.Text = cached == null ? "Nie udało się pobrać poleceń. Spróbuj ponownie." : "Pokazuję ostatnie zapisane propozycje.";
        }
        finally
        {
            if (feedRun == run) { feedRun = null; FeedRefresh.IsEnabled = true; }
        }
    }
    private void ShowResults(List<Song> songs, string heading)
    {
        feedRun?.Cancel();
        showHome=false; results=songs;
        SearchHeading.Text=heading; SectionCount.Text=songs.Count.ToString();
        FeedBack.Visibility=Visibility.Visible;
        FeedRefresh.Visibility=FeedNote.Visibility=HomeEmpty.Visibility=Visibility.Collapsed;
        Results.ItemsSource=results; Results.Visibility=Visibility.Visible;
        if(SearchPage.IsVisible) audio.Preview(results.FirstOrDefault());
    }
    private async Task Search()
    {
        string q=Query.Text.Trim();
        search?.Cancel();
        feedRun?.Cancel();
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
    private static T? FindParent<T>(DependencyObject? item) where T:DependencyObject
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
        if(e.OriginalSource is DependencyObject from && FindParent<ButtonBase>(from)==null && FindParent<ListBoxItem>(from)!=null)
            PlaySelected((ListBox)s);
    }
    private void RowKey(object s,KeyEventArgs e)
    {
        if(e.Key==Key.Enter && FindParent<ButtonBase>(e.OriginalSource as DependencyObject)==null){PlaySelected((ListBox)s);e.Handled=true;}
    }
    private void RowPlayClick(object sender,RoutedEventArgs e)
    {
        if(sender is Button { DataContext:Song song } button && FindParent<ListBox>(button) is {} list)
        { list.SelectedItem=song; PlaySelected(list); e.Handled=true; }
    }
    private void RowMenuClick(object sender,RoutedEventArgs e)
    {
        if(sender is not Button {DataContext:Song song} button || FindParent<ListBox>(button) is not {} list)return;
        list.SelectedItem=song;
        var menu=new ContextMenu{PlacementTarget=button,Placement=PlacementMode.Bottom};
        FillMenu(menu,list,song);menu.IsOpen=true;e.Handled=true;
    }
    private void AttachMenu(ListBox list)
    {
        list.PreviewMouseRightButtonDown+=(_,e)=>{if(FindParent<ListBoxItem>(e.OriginalSource as DependencyObject) is {} row)row.IsSelected=true;};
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
        if(e.Key==Key.F11){if(CinemaPage.IsVisible)ShowCinema(false);else SetFull(!full);e.Handled=true;return;}
        if(e.Key==Key.Escape && full){if(CinemaPage.IsVisible)ShowCinema(false);else SetFull(false);e.Handled=true;return;}
        if(e.Key==Key.F && Keyboard.Modifiers==ModifierKeys.None && FindParent<TextBox>(e.OriginalSource as DependencyObject)==null){ShowCinema(!CinemaPage.IsVisible);e.Handled=true;return;}
        if(e.Key!=Key.Space || Keyboard.Modifiers!=ModifierKeys.None)return;
        var target=e.OriginalSource as DependencyObject;
        if(FindParent<TextBox>(target)!=null||FindParent<ButtonBase>(target)!=null||FindParent<ComboBox>(target)!=null||FindParent<Slider>(target)!=null)return;
        if(audio.Current!=null){audio.Toggle();e.Handled=true;}
    }
    private void MoveSong(Song song,int step){if(detail==null)return;int n=detail.Songs.IndexOf(song),to=n+step;if(n<0||to<0||to>=detail.Songs.Count)return;detail.Songs.RemoveAt(n);detail.Songs.Insert(to,song);audio.Sync(detail);SaveDetail();Tracks.SelectedIndex=to;}
    private void ShowShelf()
    {
        durationRun?.Cancel();
        durationTimer.Stop();
        detail=null;ShelfEmpty.Visibility=library.Playlists.Count==0?Visibility.Visible:Visibility.Collapsed;LibraryTitle.Text="Biblioteka";Shelf.Visibility=ShelfTools.Visibility=Visibility.Visible;
        Detail.Visibility=DetailTools.Visibility=Visibility.Collapsed;Shelf.ItemsSource=library.Playlists;Shelf.Items.Refresh();
    }
    private void ShowList(Playlist p)
    {
        if (detail != p) durationRun?.Cancel();
        detail=p;Go(LibraryPage);ShelfEmpty.Visibility=Visibility.Collapsed;
        NoTracks.Visibility=p.Songs.Count==0?Visibility.Visible:Visibility.Collapsed;
        Shuffle.IsEnabled=p.Songs.Count>1;audio.Preview(p.Songs.FirstOrDefault());LibraryTitle.Text=p.Name;Shelf.Visibility=ShelfTools.Visibility=Visibility.Collapsed;
        Detail.Visibility=DetailTools.Visibility=Visibility.Visible;Tracks.ItemsSource=p.Songs;Tracks.Items.Refresh();
        Shuffle.IsChecked=p.Shuffle;Misses.ItemsSource=p.Missing;Misses.Items.Refresh();
        ScheduleDurations();
        RetryMissing.Visibility=MissPanel.Visibility=p.Missing.Count>0 && import==null?Visibility.Visible:Visibility.Collapsed;
        MissPanel.Header="Bez dopasowania ("+p.Missing.Count+")";
    }
    private void SaveDetail()
    {
        library.Save();
        if(LibraryPage.IsVisible){if(detail!=null)ShowList(detail);else ShowShelf();}
        else if(SearchPage.IsVisible && showHome)Home();
    }

    private void ScheduleDurations()
    {
        durationTimer.Stop();
        if (ready && detail != null && Tracks.IsVisible && import == null && durationRun == null) durationTimer.Start();
    }

    private async void LoadDurations()
    {
        durationTimer.Stop();
        if (!Tracks.IsVisible || detail == null || durationRun != null || import != null) return;
        var panel = FindPanel(Tracks);
        if (panel == null) return;
        var visible = panel.Children.OfType<ListBoxItem>()
            .Where(item => item.IsVisible && item.DataContext is Song)
            .Select(item => (Song)item.DataContext)
            .Where(s => s.DurationMs == 0 && durationRetry.GetValueOrDefault(s.Key) <= DateTime.UtcNow)
            .DistinctBy(s => s.Key).Take(16).ToList();
        if (visible.Count == 0) return;
        using var run = CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        durationRun = run;
        var found = new Dictionary<string,Song>();
        try
        {
            foreach (var local in visible.Where(s=>s.FilePath.Length>0))
            {
                try
                {
                    if (File.Exists(local.FilePath))
                        found[local.Key] = await Task.Run(() => Library.Local(local.FilePath,false), run.Token);
                }
                catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { }
            }
            if (found.Count == 0)
                foreach (var song in await catalog.Batch(visible.Select(s=>s.Id),false,run.Token))
                    found[song.Key] = song;
        }
        catch (Exception) { /* Metadata is optional. Playback can also supply the duration. */ }
        finally
        {
            durationRun = null;
            if (!run.IsCancellationRequested)
            {
                foreach (var source in visible)
                    if ((source.FilePath.Length > 0 || !found.Values.Any(s=>s.FilePath.Length > 0)) &&
                        (!found.TryGetValue(source.Key,out var hit) || hit.DurationMs == 0))
                        durationRetry[source.Key] = DateTime.UtcNow.AddMinutes(10);
                foreach (var song in library.Playlists.SelectMany(p => p.Songs))
                    if (found.TryGetValue(song.Key, out var item)) song.UpdateMetadata(item);
                if (found.Count > 0)
                {
                    try { library.Save(); }
                    catch (Exception ex) when (ex is IOException or UnauthorizedAccessException) { Status.Text="Nie udało się zapisać długości utworów."; }
                }
            }
            ScheduleDurations();
        }
    }

    private static VirtualizingStackPanel? FindPanel(DependencyObject node)
    {
        if (node is VirtualizingStackPanel panel) return panel;
        for (int i = 0; i < VisualTreeHelper.GetChildrenCount(node); i++)
            if (FindPanel(VisualTreeHelper.GetChild(node,i)) is {} result) return result;
        return null;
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
        p.Songs.Add(song.Copy());audio.Sync(p);SaveDetail();Status.Text="Dodano do "+p.Name;
    }
    private void SaveCurrent(object s,RoutedEventArgs e){if(audio.Current is {} song && detail!=null)Add(song,detail);}
    private void AddCurrent(object s,RoutedEventArgs e){if(audio.Current is {} song)ChooseList(song,AddCurrentButton);}
    private void ChooseList(Song song,UIElement anchor)
    {
        var menu=new ContextMenu{PlacementTarget=anchor,Placement=PlacementMode.Bottom};
        foreach(var p in library.Playlists){var item=new MenuItem{Header=p.Name};item.Click+=(_,_)=>Add(song,p);menu.Items.Add(item);}
        var create=new MenuItem{Header="+  Nowa playlista"};create.Click+=(_,_)=>{if(Prompt("Nowa playlista","Nazwa playlisty") is {} n){var p=new Playlist{Name=n};library.Playlists.Add(p);Add(song,p);}};menu.Items.Add(create);
        menu.IsOpen=true;
    }
    private void OpenFiles(object s,RoutedEventArgs e)
    {
        var d=new OpenFileDialog{Multiselect=true,Filter="Pliki audio|*.mp3;*.wav;*.flac;*.ogg;*.opus;*.m4a;*.aac;*.wma;*.aiff|Wszystkie pliki|*.*"};
        if(d.ShowDialog(this)==true)LoadFiles(d.FileNames);
    }
    private async void LoadFiles(IEnumerable<string> paths)
    {
        try
        {
            // Tags and covers come from the disk. A large selection must not freeze the window.
            if (paths.Count() > 1) Status.Text="Czytam pliki…";
            var songs=await Task.Run(()=>paths.Where(File.Exists).Select(p=>Library.Local(p)).ToList(),life.Token);
            Status.Text="";
            if(songs.Count==0)return;
            search?.Cancel();ShowResults(songs,"Pliki z komputera");Go(SearchPage);audio.Start(songs,0,null);
        }
        catch(OperationCanceledException){}
        catch(Exception ex){Status.Text=ex.Message;}
    }
    private async void ImportClick(object s,RoutedEventArgs e)
    {
        if (import!=null) { Status.Text="Import już trwa."; return; }
        var dialog=new ImportWindow { Owner=this };
        if (dialog.ShowDialog()==true && dialog.Key is {} key) await Import(key);
    }
    private async void RetryImport(object s,RoutedEventArgs e)
    {
        if (detail is {} p) await Import(p.Source.Length>0?p.Source:p.Spotify,true);
    }
    private async Task Import(string id,bool retry=false)
    {
        if(import!=null || id.Length==0){Status.Text="Sprawdź playlistę i zakończ poprzedni import.";return;}
        var run=CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        import=run;
        CancelImport.Visibility=Visibility.Visible;
        var provider=Catalog.Provider(id);
        try
        {
            Status.Text=$"{provider}  ·  Odczytuję publiczną playlistę…";
            var p=library.Playlists.FirstOrDefault(x=>Catalog.Identity(x.Source.Length>0?x.Source:x.Spotify)==Catalog.Identity(id));
            List<Missing> rows;
            if (retry && p!=null) rows=p.Missing.ToList();
            else
            {
                var result=await catalog.ReadPlaylist(id,run.Token);
                run.Token.ThrowIfCancellationRequested();
                rows=result.Rows.Select((row,i)=>row with {Position=i}).ToList();
                if(p==null)
                {
                    p=new Playlist {Name=result.Name};
                    if (provider=="Spotify") p.Spotify=id;
                    else p.Source=id;
                    library.Playlists.Add(p);
                }
            }
            var completed=p.Songs.Select(t=>t.ImportKey).ToHashSet();
            rows.RemoveAll(t=>completed.Contains(t.Key));
            var known=p.Missing.Select(t=>t.Key).ToHashSet();
            p.Missing.AddRange(rows.Where(t=>known.Add(t.Key)));
            library.Save();
            ShowList(p);
            int added=0;
            var direct=new Dictionary<string,Song>();
            for(int i=0;i<rows.Count;++i)
            {
                run.Token.ThrowIfCancellationRequested();
                var t=rows[i];
                Status.Text=$"{provider}   ·   {i+1} / {rows.Count}   ·   {t.Name}";
                Song? match=null;
                try
                {
                    if (provider=="SoundCloud")
                    {
                        if (i%16==0)
                        {
                            direct.Clear();
                            var ids=rows.Skip(i).Take(16).Select(r=>r.Id[3..]);
                            foreach(var song in await catalog.Batch(ids,false,run.Token)) direct[song.Id]=song;
                        }
                        if (direct.TryGetValue(t.Id[3..],out var exact)) match=exact.Copy();
                    }
                    else match=Catalog.Match(t,await catalog.Search(t.Artist+" "+t.Name,run.Token));
                }
                catch(Exception ex) when (ex is IOException or TimeoutException or System.Net.Http.HttpRequestException)
                {
                    // The row is already on disk and can be retried later.
                }
                run.Token.ThrowIfCancellationRequested();
                if (match==null) continue;
                p.Missing.RemoveAll(x=>x.Key==t.Key);
                match.ImportKey=t.Key;
                match.ImportPosition=t.Position;
                int next=p.Songs.FindIndex(x=>x.ImportPosition>t.Position);
                if (next<0) p.Songs.Add(match);
                else p.Songs.Insert(next,match);
                ++added;
                if (provider!="SoundCloud" || i%16==15 || i+1==rows.Count)
                {
                    library.Save();
                    if(detail==p) { Tracks.Items.Refresh(); Misses.Items.Refresh(); NoTracks.Visibility=Visibility.Collapsed; }
                }
            }
            library.Save();
            Status.Text=$"{provider}   ·   Dodano {added}   ·   Na liście {p.Songs.Count}   ·   Do ponowienia {p.Missing.Count}";
        }
        catch(OperationCanceledException) when(run.IsCancellationRequested){Status.Text="Import zatrzymany. Wklej link ponownie, żeby wznowić.";}
        catch(Exception ex){Status.Text=ex is IOException or InvalidDataException ? ex.Message : $"Nie udało się odczytać listy z {provider}. Sprawdź dostęp i link.";}
        finally
        {
            import=null;run.Dispose();CancelImport.Visibility=Visibility.Collapsed;
            if(detail!=null && LibraryPage.IsVisible)ShowList(detail);else if(SearchPage.IsVisible && showHome) Home();
        }
    }
    private void StopImport(object s,RoutedEventArgs e)=>import?.Cancel();
    private void OpenOriginal(object s,MouseButtonEventArgs e)
    {
        if(Misses.SelectedItem is Missing m && Catalog.Original(m.Id) is {} url)
            Process.Start(new ProcessStartInfo(url){UseShellExecute=true});
    }
    private string? Prompt(string title,string hint,string value="")
    {
        var win=new Window{Owner=this,Title=title,Width=420,SizeToContent=SizeToContent.Height,WindowStartupLocation=WindowStartupLocation.CenterOwner,ResizeMode=ResizeMode.NoResize,Foreground=Foreground,FontFamily=FontFamily,FontSize=FontSize,Background=(Brush)FindResource("Night")};
        win.SourceInitialized+=(_,_)=>Glass.Caption(win,Color.FromRgb(22,48,58));
        var box=new StackPanel{Margin=new Thickness(24,20,24,22)};var input=new TextBox{Text=value,MaxLength=500,Margin=new Thickness(0,9,0,14)};
        box.Children.Add(new TextBlock{Text=hint});box.Children.Add(input);var ok=new Button{Content="Zatwierdź",IsDefault=true,Style=(Style)FindResource("Primary"),HorizontalAlignment=HorizontalAlignment.Right};
        ok.Click+=(_,_)=>{if(!string.IsNullOrWhiteSpace(input.Text))win.DialogResult=true;};box.Children.Add(ok);win.Content=box;win.Loaded+=(_,_)=>{input.Focus();input.SelectAll();};win.PreviewKeyDown+=(_,e)=>{if(e.Key==Key.Escape)win.Close();};
        return win.ShowDialog()==true?input.Text.Trim():null;
    }

    private void Refresh()
    {
        if(!ready)return;
        ShowQuality();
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
        if(CinemaPage.IsVisible && (CinemaTitle.Text!=MiniTitle.Text || CinemaArtist.Text!=MiniArtist.Text))LoadPoster();
        Tick();UpdateTimer();
    }
    private void UpdateTimer(){if(ready && audio.Playing && (WindowState!=WindowState.Minimized || library.DiscordEnabled))timer.Start();else timer.Stop();}
    private void ShowStats()
    {
        var stats = audio.Stats;
        lastStatSecond = stats.TotalMs/1000;
        StatMinutes.Text = stats.TotalMs is > 0 and < 60000 ? "<1" : (stats.TotalMs/60000).ToString("N0");
        StatTime.Text = stats.TotalMs == 0 ? "Od pierwszego odtworzenia w tej wersji" :
            "Łącznie  ·  " + Song.FormatTime(stats.TotalMs);
        var favorite = stats.Favorite;
        StatTrack.Text = favorite?.Name ?? "Jeszcze tu cicho";
        StatArtist.Text = favorite?.Artist ?? "";
        StatTrackTime.Text = favorite == null ? "Włącz muzykę, a pojawi się tu Twój faworyt." :
            "Czas słuchania  ·  " + Song.FormatTime(favorite.Ms);
        StatNotice.Text = stats.SaveFailed ? "Nie udało się odczytać lub zapisać statystyk na dysku." :
            "Statystyki obejmują słuchanie na tym komputerze od tej aktualizacji.";
        if (statImage != favorite?.Image)
        {
            statImage = favorite?.Image;
            LoadStatArt(statImage);
        }
    }
    private async void LoadStatArt(string? source)
    {
        statCover?.Cancel();
        StatArt.Background = null;
        if (string.IsNullOrWhiteSpace(source)) return;
        using var run = CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        statCover = run;
        try
        {
            var file = await Covers.FileFor(Catalog.CoverUrl(source),run.Token);
            if (file == null || run.IsCancellationRequested) return;
            var art = await Covers.Work(() => Covers.Decode(file,190), run.Token);
            if (!run.IsCancellationRequested) StatArt.Background = new ImageBrush(art) { Stretch = Stretch.UniformToFill };
        }
        catch (Exception ex) when (ex is IOException or NotSupportedException or FormatException or OperationCanceledException
            or System.Net.Http.HttpRequestException or UnauthorizedAccessException) { }
        finally { if (statCover == run) statCover=null; }
    }
    private async void LoadArt(string? source)
    {
        cover?.Cancel();Artwork.Background=MiniArt.Background=null;
        if(string.IsNullOrEmpty(source)){lights=Glass.Field();Dress();return;}
        using var run=CancellationTokenSource.CreateLinkedTokenSource(life.Token);
        cover=run;
        try{
            var path=await Covers.FileFor(source,run.Token);
            if(path==null||run.IsCancellationRequested)return;
            var (bitmap,field)=await Covers.Work(()=>(Covers.Decode(path,190),Glass.Field(path)),run.Token);
            run.Token.ThrowIfCancellationRequested();
            Artwork.Background=MiniArt.Background=new ImageBrush(bitmap){Stretch=Stretch.UniformToFill};
            // The cover lights the room behind the glass.
            lights=field;Dress();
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
    private void NormalizeChanged(object sender, RoutedEventArgs args)
    {
        if (!ready) return;
        library.Normalize = NormalizeVolume.IsChecked == true;
        TrackLevel.SetEnabled(library.Normalize);
        library.Save();
    }
    private void QualityChanged(object sender, RoutedEventArgs args)
    {
        if (!ready) return;
        audio.SetDataSaver(DataSaver.IsChecked == true);
        library.Save();
        ShowQuality();
    }
    private void ShowQuality()
    {
        QualityLabel.Text = library.DataSaver ? "Oszczędna · cel 96 kb/s" : "Najwyższa dostępna jakość";
        StreamLabel.Text = (audio.Format.Length > 0 ? audio.Format + "   ·   " : "") + "Zmiana od następnego uruchomienia utworu";
    }
    private void OpenDiscord(object sender, RoutedEventArgs args)
    {
        try { Process.Start(new ProcessStartInfo("https://discord.com/developers/applications"){UseShellExecute=true}); }
        catch (System.ComponentModel.Win32Exception) { DiscordStatus.Text = "discord.com/developers/applications"; }
    }
    private void DiscordChanged(object sender, RoutedEventArgs args)
    {
        if (!ready) return;
        string id = DiscordId.Text.Trim();
        if (sender==ShareDiscord && ShareDiscord.IsChecked!=true) library.DiscordEnabled=false;
        else
        {
            if (!DiscordPresence.ValidId(id) && (id.Length>0 || sender==ShareDiscord))
            {
                ShareDiscord.IsChecked=library.DiscordEnabled;
                DiscordStatus.Text="Wklej numeryczne Application ID (17–20 cyfr).";
                return;
            }
            library.DiscordId=id;
            library.DiscordEnabled=id.Length>0 && ShareDiscord.IsChecked==true;
            ShareDiscord.IsChecked=library.DiscordEnabled;
        }
        library.Save();
        DiscordStatus.Text = id.Length>0 ? "ID zapisane · udostępnianie wyłączone" : "Udostępnianie wyłączone";
        Tick();
        UpdateTimer();
    }
    private void Tick()
    {
        var track = library.DiscordEnabled && audio.Wanted && audio.Playing ? audio.Current : null;
        discord.Update(track==null ? "" : library.DiscordId, track?.Name??"", track?.Artist??"", audio.Position, audio.Duration);
        if (library.DiscordEnabled) DiscordStatus.Text = track==null ? "Włącz odtwarzanie" : discord.Status;
        if (StatsPage.IsVisible && lastStatSecond != audio.Stats.TotalMs/1000) ShowStats();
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
    private void MiniUp(object s,MouseButtonEventArgs e){if(!Mini.IsMouseCaptured)return;var dx=e.GetPosition(Mini).X-miniStart.X;Mini.ReleaseMouseCapture();if(Math.Abs(dx)>40)audio.Skip(dx<0?1:-1);else OpenPlayer();}
    private void ArtClick(object s,MouseButtonEventArgs e)=>OpenPlayer();
    private void OpenPlayer(){if(CinemaPage.IsVisible)ShowCinema(false);Go(PlayerPage);}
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
        }catch(Exception){
            // Windows without the media features has no system controls. The player works without them.
            system=null;
        }
    }
    private void EqChanged(object s,RoutedEventArgs e)
    {
        if (!ready) return;
        library.Eq = EqOn.IsChecked == true;
        CommitEq();
    }
    private void CommitEq()
    {
        audio.Equalize();
        library.Save();
        DrawCurve();
    }
    private void SelectMode(object sender,RoutedEventArgs e)
    {
        if (!ready) return;
        library.Studio = sender==StudioMode;
        library.Eq = true;
        EqOn.IsChecked = true;
        ShowMode();
        CommitEq();
    }
    private void ShowMode()
    {
        selectedBand=0;
        dragged=-1;
        ClassicMode.Style=(Style)FindResource(library.Studio ? typeof(Button) : "Primary");
        StudioMode.Style=(Style)FindResource(library.Studio ? "Primary" : typeof(Button));
        ModeHint.Text=library.Studio
            ? "10 niezależnych pasm · Wzorzec C łagodzi górę i podkreśla wyższy bas. Wyzeruj ustawia wszystkie pasma na 0 dB."
            : "6 pasm · Wybierz Studio C, żeby porównać brzmienie. Oba tryby pamiętają własne ustawienia.";
        MaxGain.Text=$"+{RangeDb} dB";
        MinGain.Text=$"−{RangeDb} dB";
        Bands.Children.Clear();
        Bands.Columns=BandNames.Length;
        foreach(string hz in BandNames) Bands.Children.Add(new TextBlock
            {Text=hz,HorizontalAlignment=HorizontalAlignment.Center,FontSize=library.Studio ? 11 : 12});
        RefreshPresets();
        EqValue.Text=BuiltIn.Concat(Custom).FirstOrDefault(p=>p.Value.SequenceEqual(library.ActiveGains)).Key ?? "Ręcznie";
    }
    private void SetGains(double[] gains)
    {
        if (library.Studio) library.StudioGains=gains;
        else library.Gains=gains;
    }
    private void RefreshPresets()
    {
        PresetButtons.Children.Clear();
        foreach (var (name,values) in BuiltIn.Concat(Custom))
        {
            if (values.Length != BandNames.Length) continue;
            var button = new Button { Content = name, Tag = values, Margin = new Thickness(0,0,7,6),
                MaxWidth = 210, ToolTip = name, Padding = new Thickness(14,5,14,5), MinHeight = 32 };
            if (BuiltIn.ContainsKey(name))
                AutomationProperties.SetAutomationId(button, (library.Studio ? "StudioPreset" : "EqPreset") + PresetButtons.Children.Count);
            button.Click += (_,_) =>
            {
                SetGains(values.ToArray());
                library.Eq = true;
                EqOn.IsChecked = true;
                EqValue.Text = name;
                CommitEq();
            };
            PresetButtons.Children.Add(button);
        }
        MarkPreset();
    }
    private void MarkPreset()
    {
        foreach (Button button in PresetButtons.Children)
        {
            bool active = ((double[])button.Tag).SequenceEqual(library.ActiveGains);
            button.Style = active ? (Style)FindResource("Primary") : (Style)FindResource(typeof(Button));
        }
    }
    private void SavePreset(object s,RoutedEventArgs e)
    {
        if (Prompt("Zapisz preset","Nazwa ustawienia") is not {} name) return;
        if (BuiltIn.ContainsKey(name) || name == "Ręcznie") name += " (własny)";
        Custom[name] = library.ActiveGains.ToArray();
        RefreshPresets();
        EqValue.Text = name;
        library.Save();
    }
    private void ResetEq(object s,RoutedEventArgs e)
    {
        SetGains(new double[BandNames.Length]);
        EqValue.Text = "0 dB";
        CommitEq();
    }
    private void EqSize(object s,SizeChangedEventArgs e){if(ready)DrawCurve();}
    private Point BandPoint(int i)=>new(EqCanvas.ActualWidth*(i+.5)/BandNames.Length,8+(RangeDb-library.ActiveGains[i])*(EqCanvas.ActualHeight-16)/(2*RangeDb));
    private void DrawCurve()
    {
        EqCanvas.IsEnabled = library.Eq;
        MarkPreset();
        if(EqCanvas.ActualWidth<30)return;
        EqCanvas.Children.Clear();var ink=(Brush)FindResource("Mint");double h=EqCanvas.ActualHeight;
        var grid=(Brush)FindResource("Line");
        EqCanvas.Children.Add(new Line{X1=0,X2=EqCanvas.ActualWidth,Y1=h/2,Y2=h/2,Stroke=grid});
        for(int i=0;i<BandNames.Length;i++){var pt=BandPoint(i);EqCanvas.Children.Add(new Line{X1=pt.X,X2=pt.X,Y1=6,Y2=h-6,Stroke=grid,StrokeThickness=1});}
        var geometry=new StreamGeometry();using(var ctx=geometry.Open()){
            var prev=BandPoint(0);ctx.BeginFigure(prev,false,false);
            for(int i=1;i<BandNames.Length;i++){var p=BandPoint(i);double mid=(prev.X+p.X)/2;ctx.BezierTo(new(mid,prev.Y),new(mid,p.Y),p,true,false);prev=p;}
        }
        var fill=PathGeometry.CreateFromGeometry(geometry).Clone();
        var area=fill.Figures[0];area.IsFilled=true;area.IsClosed=true;
        area.Segments.Add(new LineSegment(new(BandPoint(BandNames.Length-1).X,h),false));
        area.Segments.Add(new LineSegment(new(BandPoint(0).X,h),false));
        EqCanvas.Children.Add(new System.Windows.Shapes.Path{Data=fill,Fill=(Brush)FindResource("EqualizerFill")});
        EqCanvas.Children.Add(new System.Windows.Shapes.Path{Data=geometry,Stroke=ink,StrokeThickness=3});
        for(int i=0;i<BandNames.Length;i++)
        {
            var pt=BandPoint(i);
            bool active=EqCanvas.IsKeyboardFocused && selectedBand==i;
            double size=active ? 16 : 12;
            var dot=new Ellipse { Width=size, Height=size, Fill=Brushes.White,
                Stroke=ink, StrokeThickness=active ? 3 : 1, IsHitTestVisible=false };
            Canvas.SetLeft(dot,pt.X-size/2);
            Canvas.SetTop(dot,pt.Y-size/2);
            EqCanvas.Children.Add(dot);
        }
        Bands.Opacity=EqCanvas.Opacity=library.Eq ? 1 : .42;
    }
    private void EqFocus(object s,KeyboardFocusChangedEventArgs e) => DrawCurve();
    private void EqDown(object s,MouseButtonEventArgs e)
    {
        if (!ready || !library.Eq) return;
        var point=e.GetPosition(EqCanvas);
        selectedBand=dragged=Math.Clamp((int)(point.X*BandNames.Length/EqCanvas.ActualWidth),0,BandNames.Length-1);
        EqCanvas.Focus();
        EqCanvas.CaptureMouse();
        ChangeBand(point.Y);
    }
    private void EqMove(object s,MouseEventArgs e)
    {
        if (dragged>=0) ChangeBand(e.GetPosition(EqCanvas).Y);
    }
    private void ChangeBand(double y) =>
        AdjustBand(Math.Round(RangeDb-(y-8)*2*RangeDb/(EqCanvas.ActualHeight-16),library.Studio ? 1 : 0));
    private void AdjustBand(double gain)
    {
        gain=Math.Clamp(gain,-RangeDb,RangeDb);
        EqValue.Text=$"{BandNames[selectedBand]} · {gain:+0.#;-0.#;0} dB";
        if (library.ActiveGains[selectedBand]!=gain)
        {
            library.ActiveGains[selectedBand]=gain;
            audio.Equalize();
        }
        DrawCurve();
    }
    private void EqKey(object s,KeyEventArgs e)
    {
        if (!library.Eq) return;
        if (e.Key is Key.Left or Key.Right)
            selectedBand=Math.Clamp(selectedBand+(e.Key==Key.Right?1:-1),0,BandNames.Length-1);
        else if (e.Key is not (Key.Up or Key.Down)) return;
        AdjustBand(library.ActiveGains[selectedBand]+(e.Key==Key.Up?1:e.Key==Key.Down?-1:0));
        if (e.Key is Key.Up or Key.Down) library.Save();
        e.Handled=true;
    }
    private void EqUp(object s,MouseButtonEventArgs e){if(EqCanvas.IsMouseCaptured)EqCanvas.ReleaseMouseCapture();}
    private void EqLost(object s,MouseEventArgs e){if(dragged>=0){dragged=-1;library.Save();}}
}
