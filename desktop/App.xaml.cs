using System.Windows;
namespace Lunora;
public partial class App : Application
{
    private Mutex? instance;
    protected override void OnStartup(StartupEventArgs e)
    {
        base.OnStartup(e);
        instance = new Mutex(true, @"Local\Lunora.Desktop", out bool first);
        if (!first) { MessageBox.Show("Lunora jest już otwarta."); Shutdown(); return; }
        try { var window = new MainWindow(e.Args); MainWindow = window; window.Show(); }
        catch (Exception ex) { MessageBox.Show(ex.Message, "Lunora"); Shutdown(); }
    }
    protected override void OnExit(ExitEventArgs e) { instance?.Dispose(); base.OnExit(e); }
}