// Hjälper genomgangen att se och använda ett fönster som den själv har startat. Musen och
// tangentbordet på datorn rörs inte: allt skickas som meddelanden till just det fönstret.
// Läser ett kommando per rad och svarar med en rad.
using System;
using System.Collections.Generic;
using System.Drawing;
using System.Drawing.Imaging;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

static class Fonster {
    delegate bool Each(IntPtr window, IntPtr data);
    struct Box { public int L, T, R, B; }
    [DllImport("user32.dll")] static extern bool EnumWindows(Each each, IntPtr data);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr window, Each each, IntPtr data);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetClassName(IntPtr window, StringBuilder text, int room);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern int GetWindowText(IntPtr window, StringBuilder text, int room);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32.dll")] static extern bool IsZoomed(IntPtr window);
    [DllImport("user32.dll")] static extern bool GetWindowRect(IntPtr window, out Box box);
    [DllImport("user32.dll")] static extern bool GetClientRect(IntPtr window, out Box box);
    [DllImport("user32.dll")] static extern bool ClientToScreen(IntPtr window, ref Point p);
    [DllImport("user32.dll")] static extern bool ScreenToClient(IntPtr window, ref Point p);
    [DllImport("user32.dll")] static extern IntPtr WindowFromPoint(Point p);
    [DllImport("user32.dll")] static extern IntPtr GetAncestor(IntPtr window, uint flags);
    [DllImport("user32.dll")] static extern bool PrintWindow(IntPtr window, IntPtr dc, uint flags);
    [DllImport("user32.dll")] static extern bool PostMessage(IntPtr window, uint message, IntPtr a, IntPtr b);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] static extern IntPtr SendMessageTimeout(IntPtr window, uint message, IntPtr a, StringBuilder b, uint flags, uint wait, out IntPtr reply);
    [DllImport("user32.dll")] static extern bool SetProcessDpiAwarenessContext(IntPtr value);
    [DllImport("user32.dll")] static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32.dll")] static extern bool AttachThreadInput(uint a, uint b, bool on);
    [DllImport("user32.dll")] static extern bool SetKeyboardState(byte[] keys);
    [DllImport("kernel32.dll")] static extern uint GetCurrentThreadId();

    static uint process;
    static IntPtr selected;

    static string Class(IntPtr w) { var s = new StringBuilder(200); GetClassName(w, s, 200); return s.ToString(); }
    static string Title(IntPtr w) { var s = new StringBuilder(500); GetWindowText(w, s, 500); return s.ToString(); }

    static List<IntPtr> Windows() {
        var all = new List<IntPtr>();
        EnumWindows((w, d) => { uint p; GetWindowThreadProcessId(w, out p); if (p == process && IsWindowVisible(w)) all.Add(w); return true; }, IntPtr.Zero);
        return all;
    }

    static IntPtr Named(string name) { foreach (var w in Windows()) if (Class(w) == name) return w; return IntPtr.Zero; }
    static List<IntPtr> Frames() { return Windows().FindAll(w => Class(w) == "NorrBloodWindow"); }
    static IntPtr Field(IntPtr frame) { var found = IntPtr.Zero; EnumChildWindows(frame, (w, d) => { if (Class(w) == "Edit") found = w; return true; }, IntPtr.Zero); return found; }
    static IntPtr Place(double x, double y, double scale) { return (IntPtr)(((int)Math.Round(y * scale) << 16) | ((int)Math.Round(x * scale) & 0xffff)); }

    static void Click(IntPtr w, double x, double y, int button) {
        double s = GetDpiForWindow(w) / 96.0;
        uint down = button == 2 ? 0x204u : button == 1 ? 0x207u : 0x201u;
        PostMessage(w, 0x200, IntPtr.Zero, Place(x, y, s)); Thread.Sleep(30);
        PostMessage(w, down, (IntPtr)(button == 2 ? 2 : button == 1 ? 16 : 1), Place(x, y, s)); Thread.Sleep(30);
        PostMessage(w, down + 1, IntPtr.Zero, Place(x, y, s));
    }

    // Tangenten som användaren skulle ha tryckt på, med Ctrl (1), Skift (2) och Alt (4).
    static void Key(IntPtr w, int key, int held) {
        uint p, there = GetWindowThreadProcessId(w, out p), here = GetCurrentThreadId();
        var keys = new byte[256];
        if ((held & 1) != 0) keys[0x11] = 0x80;
        if ((held & 2) != 0) keys[0x10] = 0x80;
        if ((held & 4) != 0) keys[0x12] = 0x80;
        AttachThreadInput(here, there, true);
        SetKeyboardState(keys);
        PostMessage(w, (held & 4) != 0 ? 0x104u : 0x100u, (IntPtr)key, (IntPtr)((held & 4) != 0 ? 0x20000001 : 1));
        Thread.Sleep(120);
        SetKeyboardState(new byte[256]);
        AttachThreadInput(here, there, false);
        PostMessage(w, 0x101, (IntPtr)key, (IntPtr)unchecked((int)0xC0000001));
    }

    static string Do(string[] a) {
        if (a[0] == "process") { process = uint.Parse(a[1]); selected = IntPtr.Zero; return "ok"; }
        if (a[0] == "fonster") return string.Join(" ", Frames().ConvertAll(w => w.ToInt64().ToString()));
        if (a[0] == "synlig") {
            var target = new IntPtr(long.Parse(a[1]));
            if (!Frames().Contains(target)) return "inget mål";
            double dpi = GetDpiForWindow(target) / 96.0;
            var p = new Point((int)Math.Round(double.Parse(a[2]) * dpi), (int)Math.Round(double.Parse(a[3]) * dpi));
            return ClientToScreen(target, ref p) && GetAncestor(WindowFromPoint(p), 2) == target ? "ja" : "nej";
        }
        if (a[0] == "valj") {
            var wanted = new IntPtr(long.Parse(a[1]));
            if (!Frames().Contains(wanted)) return "inget fönster";
            selected = wanted; return "ok";
        }
        // Ett gammalt fönsternummer får aldrig styra något utanför provets process.
        var frame = selected == IntPtr.Zero ? Named("NorrBloodWindow") : Frames().Contains(selected) ? selected : IntPtr.Zero;
        if (a[0] == "finns") return frame != IntPtr.Zero ? "ja" : "nej";
        if (a[0] == "ruta") foreach (var w in Windows()) if (Class(w) == "#32770") {
            var text = ""; EnumChildWindows(w, (c, d) => { text += Title(c) + " "; return true; }, IntPtr.Zero); return text.Trim().Replace("\n", " ").Replace("\r", ""); }
        if (a[0] == "ruta") return "";
        if (a[0] == "svara") { foreach (var w in Windows()) if (Class(w) == "#32770") PostMessage(w, 0x111, (IntPtr)int.Parse(a[1]), IntPtr.Zero); return "ok"; }
        if (frame == IntPtr.Zero) return "inget fönster";
        double scale = GetDpiForWindow(frame) / 96.0;
        Box box;
        switch (a[0]) {
            case "titel": return Title(frame);
            case "lage": GetWindowRect(frame, out box); return box.L + " " + box.T;
            case "storlek": GetClientRect(frame, out box); return Math.Round(box.R / scale) + " " + Math.Round(box.B / scale) + " " + (IsZoomed(frame) ? 1 : 0);
            case "klick": Click(frame, double.Parse(a[1]), double.Parse(a[2]), a.Length > 3 ? int.Parse(a[3]) : 0); return "ok";
            // Mellan stegen går det att kontrollera var en lös flik är, eller trycka på Esc.
            case "tryck": case "flytta": case "slapp": {
                var target = frame;
                if (a.Length == 4) {
                    target = new IntPtr(long.Parse(a[3]));
                    if (!Frames().Contains(target)) return "inget mål";
                }
                double s = GetDpiForWindow(target) / 96.0;
                var pt = new Point((int)Math.Round(double.Parse(a[1]) * s), (int)Math.Round(double.Parse(a[2]) * s));
                if (target != frame && (!ClientToScreen(target, ref pt) || !ScreenToClient(frame, ref pt))) return "ingen position";
                var place = Place(pt.X, pt.Y, 1);
                if (a[0] == "tryck") PostMessage(frame, 0x200, IntPtr.Zero, place);
                uint message = a[0] == "tryck" ? 0x201u : a[0] == "flytta" ? 0x200u : 0x202u;
                if (!PostMessage(frame, message, (IntPtr)(message == 0x202u ? 0 : 1), place)) return "kunde inte dra";
                Thread.Sleep(40); return "ok";
            }
            case "dra": {
                double x = double.Parse(a[1]), y = double.Parse(a[2]), u = double.Parse(a[3]), v = double.Parse(a[4]);
                PostMessage(frame, 0x200, IntPtr.Zero, Place(x, y, scale)); PostMessage(frame, 0x201, (IntPtr)1, Place(x, y, scale));
                for (int i = 1; i <= 10; i++) { Thread.Sleep(20); PostMessage(frame, 0x200, (IntPtr)1, Place(x + (u - x) * i / 10, y + (v - y) * i / 10, scale)); }
                Thread.Sleep(50); PostMessage(frame, 0x202, IntPtr.Zero, Place(u, v, scale)); return "ok";
            }
            case "tangent": Key(frame, Convert.ToInt32(a[1], 16), int.Parse(a[2])); return "ok";
            case "falttangent": Key(Field(frame), Convert.ToInt32(a[1], 16), int.Parse(a[2])); return "ok";
            case "skriv": { var f = Field(frame); foreach (char c in a[1]) { PostMessage(f, 0x102, (IntPtr)c, (IntPtr)1); Thread.Sleep(12); } return "ok"; }
            case "falt": { var t = new StringBuilder(4000); IntPtr r; SendMessageTimeout(Field(frame), 0xD, (IntPtr)4000, t, 2, 3000, out r); return t.ToString(); }
            case "meny": return Named("NorrBloodMenu") != IntPtr.Zero ? "öppen" : "stängd";
            case "menyklick": { var m = Named("NorrBloodMenu"); if (m == IntPtr.Zero) return "ingen meny"; Click(m, double.Parse(a[1]), double.Parse(a[2]), 0); return "ok"; }
            case "bild": {
                // En meny ligger i ett eget fönster ovanpå.
                GetWindowRect(frame, out box);
                using (var all = new Bitmap(box.R - box.L, box.B - box.T)) using (var g = Graphics.FromImage(all)) {
                    foreach (var w in new[] { frame, Named("NorrBloodMenu") }) {
                        Box b; if (w == IntPtr.Zero || !GetWindowRect(w, out b) || b.R <= b.L) continue;
                        using (var one = new Bitmap(b.R - b.L, b.B - b.T)) {
                            using (var q = Graphics.FromImage(one)) { var dc = q.GetHdc(); PrintWindow(w, dc, 2); q.ReleaseHdc(dc); }
                            g.DrawImage(one, b.L - box.L, b.T - box.T);
                        }
                    }
                    all.Save(a[1], ImageFormat.Png);
                }
                return "ok";
            }
            case "stang": PostMessage(frame, 0x10, IntPtr.Zero, IntPtr.Zero); return "ok";
        }
        return "okänt kommando";
    }

    static void Main() {
        SetProcessDpiAwarenessContext((IntPtr)(-4));
        Console.InputEncoding = Console.OutputEncoding = new UTF8Encoding(false);
        for (string line; (line = Console.ReadLine()) != null;) {
            string reply;
            try { reply = Do(line.Split('\t')); } catch (Exception e) { reply = "fel: " + e.Message; }
            Console.WriteLine(reply.Replace("\n", " "));
        }
    }
}
