using System;
using System.IO;
using System.Diagnostics;
using System.Reflection;
using System.Windows.Forms;
using System.Drawing;
using Microsoft.Win32;
using System.Security.Cryptography;
[assembly: AssemblyTitle("Smooth Setup")]
[assembly: AssemblyVersion("0.7.1.0")]
class Setup {
    const string Run = @"Software\Microsoft\Windows\CurrentVersion\Run";
    const string Approved = @"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
    static Stream Resource(string name) { return Assembly.GetExecutingAssembly().GetManifestResourceStream(name); }
    static void Extract(string name, string path) {
        using (var input = Resource(name))
        using (var output = File.Create(path)) input.CopyTo(output);
    }
    static string Hash(string path) {
        using (var h = SHA256.Create())
        using (var f = File.OpenRead(path)) return Convert.ToBase64String(h.ComputeHash(f));
    }
    static void Execute(string file, string arg) {
        var info = new ProcessStartInfo(file, arg) { UseShellExecute=false, WorkingDirectory=Path.GetDirectoryName(file) };
        using (var p = Process.Start(info)) {
            if (!p.WaitForExit(60000) || p.ExitCode != 0) throw new Exception("Smooth could not finish " + arg + ".");
        }
    }
    static void Install(bool test) {
        var dir = Directory.CreateDirectory(Path.Combine(Path.GetTempPath(), Guid.NewGuid().ToString("N"))).FullName;
        var file = Path.Combine(dir,"smooth.exe");
        try {
            Extract("smooth.exe",file);
            var sum = Hash(file);
            if (test) { Execute(file,"--version"); return; }
            var installed = Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),@"Programs\Smooth\smooth.exe");
            Execute(file,"--quit");
            Execute(file,"--install");
            if (Hash(installed) != sum) throw new Exception("The installed copy did not match the installer.");
            string command = "\"" + installed + "\"";
            using (var key = Registry.CurrentUser.CreateSubKey(Run)) {
                key.SetValue("Smooth", command, RegistryValueKind.String);
                if ((string)key.GetValue("Smooth") != command) throw new Exception("Could not verify startup.");
            }
            using (var key = Registry.CurrentUser.OpenSubKey(Approved,true))
                if (key != null) key.DeleteValue("Smooth",false);
        } finally {
            try { File.Delete(file); Directory.Delete(dir); } catch (IOException) {}
        }
    }
    [STAThread] static int Main(string[] args) {
        if (args.Length == 1 && args[0] == "--verify") { Install(true); return 0; }
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        var form = new Form { Text="Smooth Setup", Font=new Font("Segoe UI",10), ClientSize=new Size(470,345),
            FormBorderStyle=FormBorderStyle.FixedDialog, MaximizeBox=false, StartPosition=FormStartPosition.CenterScreen,
            Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath), BackColor=Color.White };
        bool upgrade = File.Exists(Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData),@"Programs\Smooth\smooth.exe"));
        var title = new Label { Text=upgrade ? "Update Smooth to 0.7.1" : "Install Smooth 0.7.1", Font=new Font("Segoe UI",17,FontStyle.Bold), AutoSize=true, Left=24, Top=20 };
        var body = new Label { Left=28, Top=74, Width=420, Height=185, Text="Windows 11 x64   /   Current user only\r\n\r\nSmooth replaces the taskbar and starts at sign-in. Clipboard history, notification code detection and local AI usage checks are on by default. You can change these in Settings.\r\n\r\nSmooth converts the clipboard index to Windows account encryption. Older builds cannot read it. Images stay separate." };
        var source = new LinkLabel { Text="Source and GPL license", AutoSize=true, Left=28, Top=291 };
        source.Click += delegate {
            using (var dialog = new SaveFileDialog { FileName="Smooth-source.zip", Filter="ZIP archive|*.zip" })
                if (dialog.ShowDialog(form)==DialogResult.OK)
                    try { Extract("source.zip",dialog.FileName); } catch(Exception e) { MessageBox.Show(form,e.Message); }
        };
        var button = new Button { Text=upgrade ? "Update Smooth" : "Install and start", Left=264, Top=280, Width=178, Height=42, BackColor=Color.FromArgb(0,94,172), ForeColor=Color.White, FlatStyle=FlatStyle.Flat };
        button.Click += delegate {
            button.Enabled=false; button.Text="Installing..."; button.Refresh();
            try { Install(false); form.Close(); }
            catch(Exception e) { MessageBox.Show(form,e.Message,"Smooth Setup",MessageBoxButtons.OK,MessageBoxIcon.Error); button.Text="Try again"; button.Enabled=true; }
        };
        form.Controls.AddRange(new Control[]{ title, body, source, button });
        form.AutoScaleDimensions=new SizeF(96,96); form.AutoScaleMode=AutoScaleMode.Dpi;
        Application.Run(form);
        return 0;
    }
}
