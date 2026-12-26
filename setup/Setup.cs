using System;
using System.IO;
using System.Diagnostics;
using System.Reflection;
using System.Windows.Forms;
using System.Drawing;
using Microsoft.Win32;
using System.Security.Cryptography;
[assembly: AssemblyTitle("Smooth Setup")]
[assembly: AssemblyVersion("0.8.5.0")]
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
    static readonly string Local=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    static readonly string Installed=Path.Combine(Local,@"Programs\Smooth\smooth.exe");
    static readonly string Data=Environment.GetEnvironmentVariable("SMOOTH_HOME") ?? Path.Combine(Local,"Smooth");
    static bool Startup() {
        using (var run=Registry.CurrentUser.OpenSubKey(Run))
        using (var approved=Registry.CurrentUser.OpenSubKey(Approved)) {
            var value=approved==null?null:approved.GetValue("Smooth") as byte[];
            return run!=null && run.GetValue("Smooth")!=null && (value==null || value.Length==0 || (value[0]&1)==0);
        }
    }
    static void SetStartup(bool enabled) {
        using (var run=Registry.CurrentUser.CreateSubKey(Run)) {
            if(enabled) run.SetValue("Smooth","\""+Installed+"\"",RegistryValueKind.String);
            else run.DeleteValue("Smooth",false);
        }
        using(var key=Registry.CurrentUser.OpenSubKey(Approved,true)){
            if(key!=null) key.DeleteValue("Smooth",false);
        }
        if(Startup()!=enabled) throw new Exception("Check Start with Windows in Smooth settings.");
    }
    static void Install(bool test,bool startup,bool backup,Action<int,string> report) {
        var dir=Directory.CreateDirectory(Path.Combine(Path.GetTempPath(),Guid.NewGuid().ToString("N"))).FullName;
        var file=Path.Combine(dir,"smooth.exe");
        try {
            report(12,"Checking application files…");
            Extract("smooth.exe",file);
            var sum=Hash(file);
            Execute(file,"--version");
            if(test)return;
            report(32,"Closing any running copy of Smooth…");
            Execute(file,"--quit");
            var config=Path.Combine(Data,"config.toml");
            if(backup && File.Exists(config)) {
                report(46,"Backing up your settings…");
                var backups=Directory.CreateDirectory(Path.Combine(Data,"Backups"));
                File.Copy(config,Path.Combine(backups.FullName,"settings-"+DateTime.Now.ToString("yyyyMMdd-HHmmss-fff")+".toml"),false);
            }
            report(60,"Installing Smooth for your account…");
            Execute(file,"--install-only");
            report(82,"Verifying the installation…");
            if(Hash(Installed)!=sum)throw new Exception("The installed file could not be verified. Please retry.");
            report(93,"Applying your startup preference…");
            SetStartup(startup);
            report(100,"Smooth is ready.");
        } finally {
            try {File.Delete(file);Directory.Delete(dir);} catch(IOException){} catch(UnauthorizedAccessException){}
        }
    }
    static Color Ink=Color.FromArgb(28,35,54);
    static Color Dim=Color.FromArgb(79,90,112);
    static Color Blue=Color.FromArgb(42,81,188);
    static Label TextAt(Control host,string text,int x,int y,int w,int h,float size,bool bold,Color color) {
        var label=new Label {Text=text,Left=x,Top=y,Width=w,Height=h,Font=new Font("Segoe UI",size,bold?FontStyle.Bold:FontStyle.Regular),
            ForeColor=color,BackColor=Color.Transparent,UseMnemonic=false};
        host.Controls.Add(label);return label;
    }
    static CheckBox Option(Control host,string title,int y,bool on) {
        var box=new CheckBox{Text="  "+title,Checked=on,Left=30,Top=y,Width=485,Height=30,ForeColor=Ink};
        host.Controls.Add(box);return box;
    }
    static Form Window(bool upgrade,bool preview) {
        var form=new Form{Text="Smooth Setup",Font=new Font("Segoe UI",10),ClientSize=new Size(548,536),
            FormBorderStyle=FormBorderStyle.FixedDialog,MaximizeBox=false,StartPosition=FormStartPosition.CenterScreen,
            Icon=Icon.ExtractAssociatedIcon(Application.ExecutablePath),BackColor=Color.White,
            AutoScaleMode=AutoScaleMode.None};
        var banner=new Panel{Left=0,Top=0,Width=548,Height=130,BackColor=Ink};
        banner.Paint+=delegate(object sender,PaintEventArgs e){
            var r=banner.ClientRectangle;
            var g=e.Graphics;
            g.SmoothingMode=System.Drawing.Drawing2D.SmoothingMode.AntiAlias;
            float k=r.Width/548f;
            using(var bg=new System.Drawing.Drawing2D.LinearGradientBrush(r,Color.FromArgb(20,30,58),Color.FromArgb(49,68,129),15f))g.FillRectangle(bg,r);
            for(int i=0;i<4;i++){
                using(var br=new SolidBrush(i==0||i==3?Color.FromArgb(126,177,255):Color.FromArgb(192,217,255)))
                    g.FillEllipse(br,(30+24*(i%2))*k,(43+24*(i/2))*k,20*k,20*k);
            }
        };
        form.Controls.Add(banner);
        // Paint the header text on the gradient at the same scale as the mark.
        banner.Paint+=delegate(object sender,PaintEventArgs e){
            var g=e.Graphics;
            float k=banner.Width/548f;
            using(var h=new Font("Segoe UI",25*k,FontStyle.Bold,GraphicsUnit.Pixel))
            using(var t=new Font("Segoe UI",14*k,GraphicsUnit.Pixel)){
                g.DrawString(upgrade?"Update Smooth":"Install Smooth",h,Brushes.White,91*k,32*k);
                g.DrawString("Version 0.8.5     /     Windows 11 x64",t,Brushes.LightSteelBlue,93*k,72*k);
            }
        };
        TextAt(form,"Installation options",28,152,486,30,13,true,Ink);
        var startup=Option(form,"Start Smooth when I sign in",188,!upgrade || preview || Startup());
        var launch=Option(form,"Open Smooth after installation",222,true);
        var tour=Option(form,"Show the welcome tour",256,true);
        var backup=Option(form,"Back up my settings before updating",290,upgrade);
        backup.Visible=upgrade;
        if(!upgrade){tour.Enabled=false; tour.Text="  Show the welcome tour on first launch";}
        launch.CheckedChanged+=delegate{tour.Enabled=upgrade && launch.Checked;};
        TextAt(form,upgrade?
            "Updating briefly closes Smooth. Settings backups are private. Older clipboard indexes are converted to account encryption. PNG images remain separate.":
            "Smooth replaces the taskbar while running. Clipboard history, sign-in code detection and local usage checks are on by default. The welcome tour lets you change them.",
            28,upgrade?333:301,490,78,9.5f,false,Dim);
        var progress=new ProgressBar{Left=30,Top=412,Width=488,Height=6,Visible=false};
        form.Controls.Add(progress);
        var status=TextAt(form,"Current user only   ·   No administrator access required",28,425,490,26,9,false,Dim);
        var source=new LinkLabel{Text="Source and GPL license",Left=30,Top=478,Width=218,Height=30,LinkColor=Blue,LinkBehavior=LinkBehavior.HoverUnderline};
        source.Click+=delegate{
            using(var d=new SaveFileDialog{FileName="Smooth-0.8.5-source.zip",Filter="ZIP archive|*.zip"})
                if(d.ShowDialog(form)==DialogResult.OK)try{Extract("source.zip",d.FileName);}catch(Exception e){MessageBox.Show(form,e.Message);}
        };
        var cancel=new Button{Text="Cancel",Left=242,Top=466,Width=98,Height=44,FlatStyle=FlatStyle.Flat,ForeColor=Dim};
        cancel.FlatAppearance.BorderSize=0;
        cancel.Click+=delegate{form.Close();};
        var install=new Button{Text=upgrade?"Update Smooth":"Install Smooth",Left=348,Top=466,Width=170,Height=44,
            ForeColor=Color.White,BackColor=Blue,FlatStyle=FlatStyle.Flat};
        install.FlatAppearance.BorderSize=0;
        form.Controls.AddRange(new Control[]{source,cancel,install});
        bool busy=false,done=false;
        form.FormClosing+=delegate(object sender,FormClosingEventArgs e){if(busy)e.Cancel=true;};
        install.Click+=async delegate{
            if(done){form.Close();return;}
            busy=true;
            bool start=startup.Checked,copy=backup.Checked,open=launch.Checked,show=tour.Checked;
            foreach(Control ctl in new Control[]{startup,launch,tour,backup,cancel,install,source})ctl.Enabled=false;
            install.Text=upgrade?"Updating…":"Installing…";
            progress.Visible=true;
            try {
                await System.Threading.Tasks.Task.Run(()=>Install(false,start,copy,(percent,text)=>{
                    form.Invoke(new Action(()=>{progress.Value=percent;status.Text=text;}));
                }));
                done=true;
                if(open){
                    Process.Start(new ProcessStartInfo(Installed,show?"--welcome":""){UseShellExecute=false,WorkingDirectory=Path.GetDirectoryName(Installed)});
                    busy=false;form.Close();return;
                }
                status.Text="Installed. Open Smooth from the Start menu.";
                cancel.Visible=false;
            } catch(Exception ex) {
                status.Text=done?"Installed. Open Smooth from Start.":"Setup stopped. Check the error and retry.";
                MessageBox.Show(form,ex.Message,"Smooth Setup",MessageBoxButtons.OK,MessageBoxIcon.Warning);
            } finally {
                busy=false;
                if(!form.IsDisposed){
                    install.Text=done?"Done":"Retry";
                    install.Enabled=source.Enabled=true;
                    if(!done){startup.Enabled=launch.Enabled=backup.Enabled=cancel.Enabled=true;tour.Enabled=upgrade && launch.Checked;}
                }
            }
        };
        form.AcceptButton=install;form.CancelButton=cancel;
        form.AutoScaleDimensions=new SizeF(96,96);
        form.AutoScaleMode=AutoScaleMode.Dpi;
        return form;
    }
    [STAThread] static int Main(string[] args){
        if(args.Length==1 && args[0]=="--verify"){Install(true,false,false,(p,t)=>{});return 0;}
        Application.EnableVisualStyles();
        Application.SetCompatibleTextRenderingDefault(false);
        if(args.Length==1 && args[0]=="--preview"){
            foreach(bool upgrade in new[]{false,true})using(var f=Window(upgrade,true)){
                f.TopLevel=false; f.Visible=true; f.CreateControl();f.PerformLayout();
                using(var b=new Bitmap(f.Width,f.Height)){
                    f.DrawToBitmap(b,new Rectangle(Point.Empty,b.Size));
                    b.Save(upgrade?"upgrade-080.png":"install-080.png",System.Drawing.Imaging.ImageFormat.Png);
                }
            }
            return 0;
        }
        Application.Run(Window(File.Exists(Installed),false));return 0;
    }
}
