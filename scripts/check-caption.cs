// Built in a temporary directory by check-caption.py. No global input or desktop capture.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.IO;
using System.Runtime.InteropServices;
using System.Runtime.InteropServices.WindowsRuntime;
using System.Text;
using System.Threading;
using System.Threading.Tasks;
using System.Windows.Automation;
using Windows.Graphics.Capture;
using Windows.Graphics.DirectX;
using Windows.Graphics.DirectX.Direct3D11;
using Windows.Graphics.Imaging;

public sealed class CaptionCheck {
    [DllImport("user32")] static extern IntPtr SetThreadDpiAwarenessContext(IntPtr value);
    [DllImport("user32")] static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32", CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr h, StringBuilder name, int count);
    [DllImport("user32")] static extern IntPtr GetForegroundWindow();
    [DllImport("user32")] static extern bool IsIconic(IntPtr h);
    [DllImport("user32")] static extern bool IsZoomed(IntPtr h);
    [DllImport("user32")] static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32")] static extern bool ShowWindowAsync(IntPtr h, int cmd);
    [DllImport("user32")] static extern uint GetDpiForWindow(IntPtr h);
    [DllImport("user32")] static extern bool GetWindowRect(IntPtr h, out Rect rect);
    [DllImport("user32")] static extern bool GetClientRect(IntPtr h, out Rect rect);
    [DllImport("user32")] static extern bool ClientToScreen(IntPtr h, ref Point p);
    [DllImport("user32")] static extern bool GetGUIThreadInfo(uint thread, ref Gui info);
    delegate bool EnumWindow(IntPtr window, IntPtr data);
    [DllImport("user32")] static extern bool EnumThreadWindows(uint thread, EnumWindow callback, IntPtr data);
    [DllImport("user32")] static extern bool GetMenuBarInfo(IntPtr h, int obj, int item, ref MenuBar info);
    [DllImport("user32")] static extern uint GetMenuState(IntPtr menu, uint command, uint flags);
    [DllImport("user32")] static extern bool PostMessageW(IntPtr h, int msg, IntPtr w, IntPtr l);
    [DllImport("user32")] static extern IntPtr SendMessageTimeoutW(IntPtr h, int msg, IntPtr w, IntPtr l, int flags, int ms, out IntPtr result);
    [StructLayout(LayoutKind.Sequential)] struct Rect { public int Left, Top, Right, Bottom; }
    [StructLayout(LayoutKind.Sequential)] struct Gui {
        public int Size, Flags;
        public IntPtr Active, Focus, Capture, Menu, Move, Caret;
        public Rect Bounds;
    }
    [StructLayout(LayoutKind.Sequential)] struct MenuBar {
        public int Size;
        public Rect Bounds;
        public IntPtr Menu, Submenu;
        public uint Flags;
    }
    readonly Process app;
    readonly string folder;
    IntPtr hwnd;
    uint thread;
    readonly Dictionary<string,string> report = new Dictionary<string,string> {
        {"1 snap target and toggle", "fail - not reached"},
        {"2 drag and double click", "fail - not reached"},
        {"2 system menu - right click", "fail - not reached"},
        {"2 system menu - Alt+Space", "fail - not reached"},
        {"2 system menu - context request", "fail - not reached"},
        {"3 resize", "fail - not reached"},
        {"4 touch and pen including long press", "manual"},
        {"5 contrast", "manual"},
        {"6 active and inactive captures", "fail - not reached"},
        {"7 current DPI", "fail - not reached"},
        {"8 automation", "fail - not reached"},
        {"8 restored band", "fail - not reached"},
        {"8 maximized band", "fail - not reached"},
        {"shutdown", "fail - not reached"}
    };
    CaptionCheck(Process app, string folder) { this.app = app; this.folder = folder; }

    static void Require(bool ok, string why) { if (!ok) throw new InvalidOperationException(why); }
    static bool Owns(int expected, int actual, string name) {
        return expected > 0 && expected == actual && name == "GpuiFast::Window";
    }
    IntPtr Window() {
        int pid;
        var name = new StringBuilder(80);
        uint tid = GetWindowThreadProcessId(hwnd, out pid);
        GetClassName(hwnd, name, name.Capacity);
        Require(!app.HasExited && tid != 0 && tid == thread && Owns(app.Id, pid, name.ToString()), "window ownership changed");
        return hwnd;
    }
    static IntPtr Pack(Point p) {
        Require((short)p.X == p.X && (short)p.Y == p.Y, "point outside message range");
        return new IntPtr((p.Y << 16) | (p.X & 65535));
    }
    int Send(int msg, int w, Point p) {
        IntPtr result;
        Require(SendMessageTimeoutW(Window(), msg, new IntPtr(w), Pack(p), 0x23, 1000, out result) != IntPtr.Zero, "message timeout");
        return result.ToInt32();
    }
    int Hit(Point p) { return Send(0x84, 0, p); }
    static void Wait(Func<bool> ready, string why, int ms = 2500) {
        var clock = Stopwatch.StartNew();
        do {
            if (ready()) return;
            Thread.Sleep(45);
        } while (clock.ElapsedMilliseconds < ms);
        throw new TimeoutException(why);
    }
    void Check(string key, Action action) {
        try { action(); report[key] = "pass"; }
        catch (Exception e) { report[key] = "fail - " + e.GetBaseException().Message; }
    }
    Rect Client() {
        Rect r;
        Point p = new Point();
        Require(GetClientRect(Window(), out r) && ClientToScreen(Window(), ref p), "no client bounds");
        r.Left = p.X; r.Top = p.Y; r.Right += p.X; r.Bottom += p.Y;
        return r;
    }
    // Scan for the actual targets. Never send a down to an assumed button.
    Point Find(int hit) {
        Rect r = Client();
        double scale = GetDpiForWindow(Window()) / 96.0;
        int y = r.Top + (int)(24 * scale);
        int start = 0;
        for (int d = 2; d < 380 * scale; d += Math.Max(1, (int)(3 * scale))) {
            if (Hit(new Point(r.Right - d, y)) == hit) {
                if (hit == 2) return new Point(r.Right - d, y);
                if (start == 0) start = d;
            } else if (start != 0) return new Point(r.Right - (start + d - 1) / 2, y);
        }
        throw new InvalidOperationException("missing hit " + hit);
    }
    void Zoomed(bool expected) {
        Wait(() => IsZoomed(Window()) == expected, "wrong window state");
        Thread.Sleep(280);
        Require(IsZoomed(Window()) == expected, "second toggle");
    }
    void ClickMax(bool expected) {
        Point p = Find(9);
        Require(Hit(p) == 9, "maximize moved");
        Send(0xa0, 9, p);
        Send(0xa1, 9, p);
        Send(0xa2, 9, p);
        Zoomed(expected);
    }
    enum MenuState { Closed, Other, SystemMenu }
    MenuState Menu() {
        var info = new Gui { Size = Marshal.SizeOf(typeof(Gui)) };
        Window();
        Require(GetGUIThreadInfo(thread, ref info), "menu state unavailable");
        // A loop alone can be an unrelated popup or keyboard menu mode.
        // TrackPopupMenu and Alt+Space set different GUI thread flags.
        bool visible = false, system = false;
        var name = new StringBuilder(80);
        Require(EnumThreadWindows(thread, (popup, unused) => {
            int pid;
            if (GetWindowThreadProcessId(popup, out pid) != thread || pid != app.Id ||
                !IsWindowVisible(popup) || GetClassName(popup, name, name.Capacity) == 0 ||
                name.ToString() != "#32768") return true;
            visible = true;
            var bar = new MenuBar { Size = Marshal.SizeOf(typeof(MenuBar)) };
            // OBJID_CLIENT gives the displayed HMENU. Check Move and Close
            // by command ID, independent of language and enabled state.
            if (GetMenuBarInfo(popup, -4, 0, ref bar) && bar.Menu != IntPtr.Zero &&
                GetMenuState(bar.Menu, 0xf010, 0) != uint.MaxValue &&
                GetMenuState(bar.Menu, 0xf060, 0) != uint.MaxValue) system = true;
            return true;
        }, IntPtr.Zero), "cannot enumerate menu windows");
        if (system && info.Active == hwnd && (info.Menu == hwnd || info.Menu == IntPtr.Zero))
            return MenuState.SystemMenu;
        return visible || (info.Flags & 0x1c) != 0 || info.Menu != IntPtr.Zero
            ? MenuState.Other : MenuState.Closed;
    }
    void Post(int msg, IntPtr w, IntPtr l) {
        Require(PostMessageW(Window(), msg, w, l), "menu request failed");
    }
    void MenuCheck(Action open) {
        Wait(() => GetForegroundWindow() == Window(), "menu requires foreground window");
        Require(Menu() == MenuState.Closed, "menu already open");
        try {
            // Opening dispatch enters a modal loop. Observe it from here.
            open();
            Wait(() => {
                Require(GetForegroundWindow() == Window(), "lost foreground during menu check");
                return Menu() == MenuState.SystemMenu;
            }, "no visible system menu on the window thread");
        } finally {
            // Queue cancellation behind a late request as well as interrupting
            // an active loop. Verify dismissal even if the opening check failed.
            try { Send(0x1f, 0, Point.Empty); }
            finally {
                Post(0x1f, IntPtr.Zero, IntPtr.Zero);
                bool closed = false;
                Wait(() => {
                    if (Menu() != MenuState.Closed) {
                        closed = false;
                        Send(0x1f, 0, Point.Empty);
                        return false;
                    }
                    if (closed) return true;
                    closed = true;
                    return false;
                }, "menu did not close");
            }
        }
    }
    InvokePattern Button(string name, int hit) {
        var root = AutomationElement.FromHandle(Window());
        var condition = new AndCondition(new PropertyCondition(AutomationElement.ControlTypeProperty, ControlType.Button),
                                         new PropertyCondition(AutomationElement.NameProperty, name));
        InvokePattern found = null;
        Wait(() => {
            foreach (AutomationElement b in root.FindAll(TreeScope.Descendants, condition)) {
                if (b.Current.ProcessId != app.Id || b.Current.IsOffscreen) continue;
                var r = b.Current.BoundingRectangle;
                object pattern;
                if (!r.IsEmpty && Hit(new Point((int)(r.Left+r.Width/2), (int)(r.Top+r.Height/2))) == hit &&
                    b.TryGetCurrentPattern(InvokePattern.Pattern, out pattern)) {
                    found = (InvokePattern)pattern;
                    return true;
                }
            }
            return false;
        }, "no visible Invoke button " + name);
        return found;
    }

    void Invoke(string name, int hit) {
        var pattern = Button(name, hit);
        Window();
        pattern.Invoke();
    }

    void Band() {
        // Use the actual caption height in physical screen coordinates.
        // Querying UI Automation can activate the tree on the next frame.
        Button("Close", 20);
        Rect client = Client();
        var root = AutomationElement.FromHandle(Window());
        var roles = new List<Condition>();
        foreach (var type in new[] { ControlType.Button, ControlType.Edit, ControlType.TabItem,
                                     ControlType.ComboBox, ControlType.Hyperlink, ControlType.MenuItem,
                                     ControlType.CheckBox, ControlType.RadioButton })
            roles.Add(new PropertyCondition(AutomationElement.ControlTypeProperty, type));
        var items = root.FindAll(TreeScope.Descendants, new OrCondition(roles.ToArray()));
        double bottom = client.Top;
        Point close = Find(20);
        foreach (AutomationElement item in items) {
            var c = item.Current;
            if (c.ProcessId != app.Id || c.IsOffscreen || c.ControlType != ControlType.Button ||
                c.Name != "Close") continue;
            var r = c.BoundingRectangle;
            if (!r.IsEmpty && r.Contains(close.X, close.Y)) bottom = r.Bottom;
        }
        Require(bottom > client.Top, "no caption bounds");
        int clients = 0, captions = 0;
        var failures = new List<string>();
        foreach (AutomationElement item in items) {
            var c = item.Current;
            if (c.ProcessId != app.Id || c.IsOffscreen) continue;
            var r = c.BoundingRectangle;
            if (r.IsEmpty || r.Width <= 0 || r.Height <= 0) continue;
            var p = new Point((int)Math.Floor(r.Left + r.Width / 2), (int)Math.Floor(r.Top + r.Height / 2));
            if (p.X < client.Left || p.X >= client.Right || p.Y < client.Top || p.Y >= bottom) continue;
            int hit = Hit(p);
            int own = c.ControlType != ControlType.Button ? 0 :
                      c.Name == "Minimize" ? 8 : c.Name == "Maximize" || c.Name == "Restore" ? 9 :
                      c.Name == "Close" ? 20 : 0;
            if (hit == 1) clients++;
            else if (own != 0 && hit == own) captions++;
            else failures.Add(c.ControlType.ProgrammaticName + " at " + p + " hit " + hit);
        }
        Require(failures.Count == 0, String.Join(", ", failures));
        Require(clients > 0 && captions == 3, "incomplete band tree");
    }

    void Probe() {
        var before = SetThreadDpiAwarenessContext(new IntPtr(-4));
        try {
            Wait(() => {
                app.Refresh();
                Require(!app.HasExited, "early exit");
                hwnd = app.MainWindowHandle;
                int pid;
                thread = GetWindowThreadProcessId(hwnd, out pid);
                return hwnd != IntPtr.Zero && pid == app.Id && IsWindowVisible(hwnd);
            }, "startup timeout", 16000);
            Window();
            // The first window appears before the profile and the shell.
            Wait(() => {
                Rect r = Client();
                double scale = GetDpiForWindow(Window()) / 96.0;
                for (int d = 10; d < 280; d += 16) {
                    if (Hit(new Point(r.Right - (int)(d * scale), r.Top + (int)(24 * scale))) == 9) return true;
                }
                return false;
            }, "caption never ready", 12000);
            Check("7 current DPI", () => {
                uint dpi = GetDpiForWindow(Window());
                Require(dpi > 0 && Find(8).X < Find(9).X && Find(9).X < Find(20).X, "button order");
            });
            Check("8 restored band", Band);
            Check("1 snap target and toggle", () => {
                Point p = Find(9);
                Send(0xa1, 9, p);
                Send(0x1f, 0, p);
                Send(0xa2, 9, p);
                Zoomed(false);
                Send(0xa1, 9, p);
                Send(0xa2, 8, Find(8));
                Zoomed(false);
                Rect client = Client();
                Send(0xa0, 9, p);
                Send(0xa1, 9, p);
                Send(0x202, 0, new Point(p.X-client.Left, p.Y-client.Top));
                Send(0xa2, 9, p);
                Zoomed(true);
                Check("8 maximized band", Band);
                ClickMax(false);
            });
            Check("3 resize", () => {
                Rect frame;
                Require(GetWindowRect(Window(), out frame), "no frame");
                int x = Find(9).X;
                Require(Hit(new Point(x,frame.Top+1)) == 12 &&
                        Hit(new Point(frame.Right-2,frame.Top+1)) == 14 &&
                        Hit(new Point(frame.Right-2,Find(20).Y)) == 11, "restored borders");
                ClickMax(true);
                Rect r = Client();
                Require(Hit(new Point(Find(9).X,r.Top)) == 9 && Hit(new Point(r.Right-1,r.Top)) == 20,
                        "maximized border");
                ClickMax(false);
            });
            Check("2 drag and double click", () => {
                Send(0xa3, 2, Find(2)); Zoomed(true);
                Send(0xa3, 2, Find(2)); Zoomed(false);
            });
            Check("2 system menu - right click", () => MenuCheck(() => {
                IntPtr point = Pack(Find(2));
                Post(0xa4, new IntPtr(2), point);
                Post(0xa5, new IntPtr(2), point);
            }));
            // Let the accelerator filter and TranslateMessage see WM_SYSKEYDOWN.
            Check("2 system menu - Alt+Space", () => MenuCheck(() =>
                Post(0x104, new IntPtr(32), new IntPtr(0x20390001))));
            // Gesture recognition still needs a physical long press.
            Check("2 system menu - context request", () => MenuCheck(() =>
                Post(0x7b, Window(), Pack(Find(2)))));
            Check("8 automation", () => {
                Button("Close",20);
                Invoke("Minimize",8);
                Wait(() => IsIconic(Window()), "minimize failed");
                ShowWindowAsync(Window(), 9);
                Wait(() => !IsIconic(Window()), "restore failed");
                Zoomed(false);
                Invoke("Maximize",9); Zoomed(true);
                Invoke("Restore",9); Zoomed(false);
            });
            Check("6 active and inactive captures", () => {
                Wait(() => GetForegroundWindow() == Window(), "window never active");
                Capture("active", true);
                ShowWindowAsync(Window(), 0);
                Wait(() => !IsWindowVisible(Window()), "hide timeout");
                ShowWindowAsync(Window(), 4);
                Wait(() => IsWindowVisible(Window()) && GetForegroundWindow() != hwnd, "window never inactive");
                Thread.Sleep(500);
                Capture("inactive", false);
            });
        } catch (Exception e) { report["probe"] = "fail - " + e.GetBaseException().Message; }
        finally {
            Check("shutdown", () => {
                if (report["8 automation"] == "pass") {
                    report["8 automation"] = "fail - Close did not complete";
                    Invoke("Close",20);
                } else {
                    Require(PostMessageW(Window(), 0x10, IntPtr.Zero, IntPtr.Zero), "close failed");
                }
                Require(app.WaitForExit(4500) && app.ExitCode == 0, "unclean exit");
                if (report["8 automation"] == "fail - Close did not complete") report["8 automation"] = "pass";
            });
            SetThreadDpiAwarenessContext(before);
        }
    }

    public static Dictionary<string,string> Run(Process app, string folder) {
        var probe = new CaptionCheck(app, folder);
        var task = Task.Run((Action)probe.Probe);
        if (!task.Wait(52000)) {
            var failure = new CaptionCheck(app, folder).report;
            failure["probe"] = "fail - timeout";
            return failure;
        }
        return probe.report;
    }

    public static void Main(string[] args) {
        if (args.Length == 1 && args[0] == "--self-test") {
            SelfTest();
            Console.WriteLine("Ownership, signed coordinates and capture interop passed");
            return;
        }
        Require(args.Length == 1 && Directory.Exists(args[0]), "missing output folder");
        var start = new ProcessStartInfo(Path.GetFullPath(@"target\debug\zephium-shell.exe"), "--temporary") {
            UseShellExecute = false, CreateNoWindow = true,
            RedirectStandardOutput = true, RedirectStandardError = true
        };
        Dictionary<string, string> result = null;
        using (var child = Process.Start(start)) {
            try {
                child.BeginOutputReadLine();
                child.BeginErrorReadLine();
                result = Run(child, args[0]);
            } finally {
                if (!child.HasExited && !child.WaitForExit(2000)) {
                    child.Kill();
                    child.WaitForExit(2000);
                    if (result != null) result["shutdown"] = "fail - timeout";
                }
            }
        }
        Console.WriteLine(new System.Web.Script.Serialization.JavaScriptSerializer().Serialize(result));
    }

    public static void SelfTest() {
        Require(CaptureFactory() != null, "window capture unavailable");
        Require(!Owns(7, 8, "GpuiFast::Window") && !Owns(7, 7, "Other") &&
                !Owns(0, 0, "GpuiFast::Window") && Owns(7, 7, "GpuiFast::Window"), "ownership");
        Require(Pack(new Point(-32, -2)).ToInt32() == unchecked((int)0xfffeffe0), "negative monitor");
        try { Pack(new Point(32768, 0)); } catch (InvalidOperationException) { return; }
        throw new Exception("overflow accepted");
    }

    [ComImport, Guid("3628E81B-3CAC-4C60-B7F4-23CE0E0C3356"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    interface ICaptureInterop {
        IntPtr CreateForWindow(IntPtr window, ref Guid iid);
    }
    [DllImport("d3d11", PreserveSig=false)]
    static extern void D3D11CreateDevice(IntPtr adapter, int driver, IntPtr module, int flags, IntPtr levels,
        int count, int sdk, out IntPtr device, IntPtr level, IntPtr context);
    [DllImport("d3d11", PreserveSig=false)]
    static extern void CreateDirect3D11DeviceFromDXGIDevice(IntPtr dxgi, out IntPtr result);

    static IDirect3DDevice Device() {
        IntPtr device, dxgi = IntPtr.Zero, result = IntPtr.Zero;
        D3D11CreateDevice(IntPtr.Zero, 1, IntPtr.Zero, 32, IntPtr.Zero, 0, 7, out device, IntPtr.Zero, IntPtr.Zero);
        try {
            var iid = new Guid("54ec77fa-1377-44e6-8c32-88fd5f44c84c");
            Marshal.ThrowExceptionForHR(Marshal.QueryInterface(device, ref iid, out dxgi));
            CreateDirect3D11DeviceFromDXGIDevice(dxgi, out result);
            return (IDirect3DDevice)Marshal.GetObjectForIUnknown(result);
        } finally {
            if (result != IntPtr.Zero) Marshal.Release(result);
            if (dxgi != IntPtr.Zero) Marshal.Release(dxgi);
            Marshal.Release(device);
        }
    }

    static ICaptureInterop CaptureFactory() {
        return (ICaptureInterop)WindowsRuntimeMarshal.GetActivationFactory(typeof(GraphicsCaptureItem));
    }

    void Capture(string name, bool active) {
        var factory = CaptureFactory();
        var iid = new Guid("79c3f95b-31f7-4ec2-a464-632ef5d30760");
        IntPtr raw = factory.CreateForWindow(Window(), ref iid);
        GraphicsCaptureItem item;
        try { item = (GraphicsCaptureItem)Marshal.GetObjectForIUnknown(raw); }
        finally { Marshal.Release(raw); }
        var size = item.Size;
        Require(size.Width > 0 && size.Height > 0 && (long)size.Width * size.Height <= 20000000, "capture size");
        using (var device = Device())
        using (var pool = Direct3D11CaptureFramePool.CreateFreeThreaded(device, DirectXPixelFormat.B8G8R8A8UIntNormalized, 1, size))
        using (var session = pool.CreateCaptureSession(item)) {
            session.IsCursorCaptureEnabled = false;
            session.StartCapture();
            Direct3D11CaptureFrame frame = null;
            Wait(() => (frame = pool.TryGetNextFrame()) != null, "capture timeout");
            using (frame)
            using (var bitmap = SoftwareBitmap.CreateCopyFromSurfaceAsync(frame.Surface).AsTask().GetAwaiter().GetResult()) {
                Require((GetForegroundWindow() == Window()) == active, "activation changed during capture");
                double dpi = GetDpiForWindow(Window()) / 96.0;
                int width = Math.Min(size.Width, (int)(240*dpi)), height = Math.Min(size.Height, (int)(90*dpi));
                var pixels = new byte[checked(size.Width * size.Height * 4)];
                bitmap.CopyToBuffer(pixels.AsBuffer());
                using (var crop = new Bitmap(width, height, PixelFormat.Format32bppRgb)) {
                    var data = crop.LockBits(new Rectangle(0,0,width,height), ImageLockMode.WriteOnly, crop.PixelFormat);
                    for (int y=0; y<height; y++)
                        Marshal.Copy(pixels, ((y+1)*size.Width-width)*4, data.Scan0+y*data.Stride, width*4);
                    crop.UnlockBits(data);
                    Require(crop.GetPixel(0,0) != crop.GetPixel(width/2,height/2) || HasDetail(crop), "blank capture");
                    crop.Save(Path.Combine(folder, name+".png"), ImageFormat.Png);
                }
            }
        }
    }
    static bool HasDetail(Bitmap image) {
        for (int y=0; y<image.Height; y++)
            for (int x=0; x<image.Width; x++)
                if (image.GetPixel(x,y) != image.GetPixel(0,0)) return true;
        return false;
    }
}
