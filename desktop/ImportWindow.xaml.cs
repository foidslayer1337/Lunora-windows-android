using System.Windows;
using System.Windows.Media;

namespace Lunora;

public partial class ImportWindow : Window
{
    internal string? Key { get; private set; }

    public ImportWindow()
    {
        InitializeComponent();
        UpdateLink();
        SourceInitialized+=(_,_)=>Glass.Caption(this,Color.FromRgb(22,48,58));
        Loaded+=(_,_)=>Link.Focus();
    }

    private void Detect(object sender,RoutedEventArgs e)
    {
        if (IsInitialized) UpdateLink();
    }

    private void UpdateLink()
    {
        var empty=string.IsNullOrWhiteSpace(Link.Text);
        Key=Catalog.PlaylistId(Link.Text);
        var provider=Catalog.Provider(Key??"");
        Hint.Visibility=empty?Visibility.Visible:Visibility.Collapsed;
        ConfirmImport.IsEnabled=Key!=null;
        ConfirmImport.Opacity=Key==null ? .48 : 1;
        Detected.Text=empty?"Link do playlisty":Key==null?"Nie rozpoznano linku. Skopiuj link do całej playlisty.":provider;
        Detected.Foreground=Key==null && !empty?Brushes.LightSalmon:(Brush)FindResource("Mint");
        Explanation.Text=provider=="SoundCloud"
            ?"Dodamy dostępne nagrania z tej listy z zachowaniem ich kolejności."
            :"Lunora wyszuka odpowiedniki na SoundCloud. Publiczny podgląd może być niepełny. Brakujące utwory możesz dopasować ponownie.";
    }

    private void Accept(object sender,RoutedEventArgs e)
    {
        if(Key!=null) DialogResult=true;
    }
}
