// Mätprogrammet. Varje webbläsare startas i ett eget Windows-jobb, så att alla dess processer räknas
// och så att bara processer som mätningen själv har startat avslutas.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Threading;

static class Win
{
    [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
    public struct STARTUPINFO { public int cb; public string r, d, t; public int x, y, xs, ys, xc, yc, f, fl; public short sw, r2; public IntPtr r3, i, o, e; }
    [StructLayout(LayoutKind.Sequential)]
    public struct PROCESS_INFORMATION { public IntPtr p, t; public int pid, tid; }
    [StructLayout(LayoutKind.Sequential)]
    public struct RECT { public int l, t, r, b; }
    public delegate bool EnumProc(IntPtr h, IntPtr l);
    [DllImport("kernel32.dll", SetLastError = true, CharSet = CharSet.Unicode)]
    public static extern bool CreateProcess(string app, StringBuilder cmd, IntPtr pa, IntPtr ta, bool inh, uint flags, IntPtr env, string dir, ref STARTUPINFO si, out PROCESS_INFORMATION pi);
    [DllImport("kernel32.dll")] public static extern uint ResumeThread(IntPtr t);
    [DllImport("kernel32.dll")] public static extern bool CloseHandle(IntPtr h);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern IntPtr CreateJobObject(IntPtr a, string n);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool AssignProcessToJobObject(IntPtr j, IntPtr p);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool TerminateJobObject(IntPtr j, uint c);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool SetInformationJobObject(IntPtr j, int k, IntPtr b, int n);
    [DllImport("kernel32.dll", SetLastError = true)] public static extern bool QueryInformationJobObject(IntPtr j, int k, IntPtr b, int n, out int ut);
    [DllImport("kernel32.dll")] public static extern bool GetSystemTimes(out long idle, out long kernel, out long user);
    [DllImport("ntdll.dll")] public static extern int NtQuerySystemInformation(int k, IntPtr b, int n, out int ut);
    [DllImport("winmm.dll")] public static extern uint timeBeginPeriod(uint ms);
    [DllImport("user32.dll")] public static extern bool EnumWindows(EnumProc p, IntPtr l);
    [DllImport("user32.dll")] public static extern bool IsWindowVisible(IntPtr h);
    [DllImport("user32.dll")] public static extern bool IsZoomed(IntPtr h);
    [DllImport("user32.dll")] public static extern IntPtr GetWindow(IntPtr h, uint c);
    [DllImport("user32.dll")] public static extern uint GetWindowThreadProcessId(IntPtr h, out int pid);
    [DllImport("user32.dll")] public static extern bool GetWindowRect(IntPtr h, out RECT r);
    [DllImport("user32.dll")] public static extern bool ShowWindow(IntPtr h, int c);
    [DllImport("user32.dll")] public static extern bool SetWindowPos(IntPtr h, IntPtr after, int x, int y, int w, int hh, uint f);
    [DllImport("user32.dll")] public static extern bool PostMessage(IntPtr h, uint m, IntPtr w, IntPtr l);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] public static extern int GetClassName(IntPtr h, StringBuilder s, int n);
    [DllImport("wtsapi32.dll", SetLastError = true)] static extern bool WTSQuerySessionInformation(IntPtr s, int id, int k, out IntPtr b, out int n);
    [DllImport("wtsapi32.dll")] static extern void WTSFreeMemory(IntPtr p);
    [DllImport("user32.dll")] public static extern bool SetProcessDpiAwarenessContext(IntPtr c);

    // Låst skärm betyder att fönstren inte ritas som vanligt, och då kan mätningen bli fel. Bara avläsning.
    // Windows svarar själv via WTSSessionInfoEx (25): flaggan på plats 16 är 0 när sessionen är låst och 1 när den är olåst.
    // OpenInputDesktop duger inte, för låsbilden visas på det vanliga skrivbordet.
    public static bool Last()
    {
        IntPtr b; int n;
        if (!WTSQuerySessionInformation(IntPtr.Zero, -1, 25, out b, out n)) return true;
        int flagga = Marshal.ReadInt32(b, 16);
        WTSFreeMemory(b);
        return flagga != 1;
    }
    public static double CpuBelastning(int ms)
    {
        long i1, k1, u1, i2, k2, u2;
        GetSystemTimes(out i1, out k1, out u1);
        Thread.Sleep(ms);
        GetSystemTimes(out i2, out k2, out u2);
        double tot = (k2 - k1) + (u2 - u1);
        return tot <= 0 ? 0 : 100.0 * (tot - (i2 - i1)) / tot;
    }
}

sealed class Webblasare
{
    public string Namn, Exe, Argument, Miljo, Fro;   // Miljo: NAMN=värde per rad
    public bool Blockering = true;
}

sealed class Minne { public double Privat, Dedikerat; public int Processer; }

// Norrs inställningar ligger i en SQLite-databas i profilen, likadan i båda versionerna. Windows har SQLite inbyggt.
static class Databas
{
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.StdCall)] static extern int sqlite3_open_v2(byte[] fil, out IntPtr db, int flaggor, IntPtr vfs);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.StdCall)] static extern int sqlite3_exec(IntPtr db, byte[] sql, IntPtr f, IntPtr a, IntPtr fel);
    [DllImport("winsqlite3.dll", CallingConvention = CallingConvention.StdCall)] static extern int sqlite3_close(IntPtr db);

    static byte[] Text(string s) { return Encoding.UTF8.GetBytes(s + "\0"); }

    // Värdet är JSON, som i Norr.
    public static void Satt(string profil, string nyckel, string varde)
    {
        IntPtr db;
        string fil = Path.Combine(profil, "norr.sqlite3"), sql = "INSERT INTO preferences(key,value) VALUES('" + nyckel + "','" + varde.Replace("'", "''") + "') ON CONFLICT(key) DO UPDATE SET value=excluded.value";
        int svar = sqlite3_open_v2(Text(fil), out db, 2, IntPtr.Zero); // finns filen inte är det ett fel
        if (svar == 0) svar = sqlite3_exec(db, Text(sql), IntPtr.Zero, IntPtr.Zero, IntPtr.Zero);
        sqlite3_close(db);
        if (svar != 0) throw new Exception("SQLite " + svar + ": " + fil);
    }
}

sealed class Instans
{
    public IntPtr Jobb;
    public double Start;
    public Webblasare W;
    public string Profil;
    int x, y, b, h;
    bool placerad;
    volatile bool slut;
    Thread vakt;

    public const string Natregel = "--host-resolver-rules=\"MAP * 127.0.0.1:8765, EXCLUDE localhost, EXCLUDE 127.0.0.1\" --no-proxy-server";

    public Instans(Webblasare w, string profil, int x, int y, int b, int h)
    {
        W = w; Profil = profil; this.x = x; this.y = y; this.b = b; this.h = h;
        Jobb = Win.CreateJobObject(IntPtr.Zero, null);
        if (Jobb == IntPtr.Zero) throw new Exception("CreateJobObject " + Marshal.GetLastWin32Error());
        IntPtr g = Marshal.AllocHGlobal(144); // JOBOBJECT_EXTENDED_LIMIT_INFORMATION: avbryts mätningen stänger Windows det som startats
        for (int i = 0; i < 144; i++) Marshal.WriteByte(g, i, 0);
        Marshal.WriteInt32(g, 16, 0x2000); // JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE
        bool ok = Win.SetInformationJobObject(Jobb, 9, g, 144);
        Marshal.FreeHGlobal(g);
        if (!ok) throw new Exception("SetInformationJobObject " + Marshal.GetLastWin32Error());
    }

    // Första anropet startar webbläsaren. Senare anrop med samma profil öppnar en ny flik i den som redan kör.
    public void Oppna(string url, bool utanNat)
    {
        string nat = utanNat ? "" : Natregel;
        string cmd = "\"" + W.Exe + "\" " + W.Argument.Replace("{profil}", Profil).Replace("{nat}", nat).Replace("{url}", url);
        SortedDictionary<string, string> env = new SortedDictionary<string, string>(StringComparer.OrdinalIgnoreCase);
        foreach (System.Collections.DictionaryEntry e in Environment.GetEnvironmentVariables()) env[(string)e.Key] = (string)e.Value;
        foreach (string rad in W.Miljo.Split('\n'))
        {
            int l = rad.IndexOf('=');
            if (l > 0) env[rad.Substring(0, l)] = rad.Substring(l + 1).Replace("{profil}", Profil).Replace("{nat}", nat);
        }
        StringBuilder eb = new StringBuilder();
        foreach (KeyValuePair<string, string> e in env) eb.Append(e.Key + "=" + e.Value + "\0");
        eb.Append("\0");
        IntPtr ep = Marshal.StringToHGlobalUni(eb.ToString());
        Win.STARTUPINFO si = new Win.STARTUPINFO(); si.cb = Marshal.SizeOf(typeof(Win.STARTUPINFO));
        Win.PROCESS_INFORMATION pi;
        double t = Server.Nu();
        bool ok = Win.CreateProcess(W.Exe, new StringBuilder(cmd), IntPtr.Zero, IntPtr.Zero, false, 0x4 | 0x400, ep, Path.GetDirectoryName(W.Exe), ref si, out pi);
        int fel = Marshal.GetLastWin32Error();
        Marshal.FreeHGlobal(ep);
        if (!ok) throw new Exception("Kunde inte starta " + W.Exe + ": " + fel);
        if (!Win.AssignProcessToJobObject(Jobb, pi.p)) throw new Exception("AssignProcessToJobObject " + Marshal.GetLastWin32Error());
        Win.ResumeThread(pi.t);
        Win.CloseHandle(pi.t); Win.CloseHandle(pi.p);
        if (Start == 0)
        {
            Start = t;
            vakt = new Thread(Placera); vakt.IsBackground = true; vakt.Start();
        }
    }

    // Alla fönster får samma storlek och läggs överst direkt när de visas.
    void Placera()
    {
        double slutTid = Server.Nu() + 20000;
        while (!slut && Server.Nu() < slutTid)
        {
            foreach (IntPtr f in Fonster())
            {
                Win.RECT r; Win.GetWindowRect(f, out r);
                if (Win.IsZoomed(f)) Win.ShowWindow(f, 1);
                if (r.l != x || r.t != y || r.r - r.l != b || r.b - r.t != h) { Win.SetWindowPos(f, new IntPtr(-1), x, y, b, h, 0x10); placerad = true; }
            }
            Thread.Sleep(placerad ? 100 : 10);
        }
    }

    public List<IntPtr> Fonster()
    {
        HashSet<int> pid = new HashSet<int>(Processer());
        List<IntPtr> ut = new List<IntPtr>();
        Win.EnumWindows(delegate(IntPtr f, IntPtr l)
        {
            int p; Win.GetWindowThreadProcessId(f, out p);
            if (!pid.Contains(p) || !Win.IsWindowVisible(f) || Win.GetWindow(f, 4) != IntPtr.Zero) return true;
            Win.RECT r; Win.GetWindowRect(f, out r);
            if (r.r - r.l > 300 && r.b - r.t > 200) ut.Add(f);
            return true;
        }, IntPtr.Zero);
        return ut;
    }

    public List<int> Processer()
    {
        List<int> ut = new List<int>();
        int n = 16 + 8 * 1024, fick;
        IntPtr b = Marshal.AllocHGlobal(n);
        try
        {
            if (Win.QueryInformationJobObject(Jobb, 3, b, n, out fick))
            {
                int antal = Marshal.ReadInt32(b, 4);
                for (int i = 0; i < antal; i++) ut.Add((int)Marshal.ReadInt64(b, 8 + 8 * i));
            }
        }
        finally { Marshal.FreeHGlobal(b); }
        return ut;
    }

    // Processortid för jobbet i ms, även för processer som redan har avslutats.
    public double Cpu()
    {
        int fick; IntPtr b = Marshal.AllocHGlobal(48);
        try
        {
            if (!Win.QueryInformationJobObject(Jobb, 1, b, 48, out fick)) return double.NaN;
            return (Marshal.ReadInt64(b, 0) + Marshal.ReadInt64(b, 8)) / 10000.0;
        }
        finally { Marshal.FreeHGlobal(b); }
    }

    // Privat arbetsmängd är samma tal som "Minne" i Aktivitetshanteraren.
    public Minne LasMinne()
    {
        HashSet<int> pid = new HashSet<int>(Processer());
        Minne m = new Minne();
        int n = 4 << 20, fick;
        IntPtr b = Marshal.AllocHGlobal(n);
        try
        {
            while (Win.NtQuerySystemInformation(5, b, n, out fick) == unchecked((int)0xC0000004)) { Marshal.FreeHGlobal(b); n *= 2; b = Marshal.AllocHGlobal(n); }
            long p = b.ToInt64();
            while (true)
            {
                IntPtr q = new IntPtr(p);
                if (pid.Contains((int)Marshal.ReadInt64(q, 80)))
                {
                    m.Privat += Marshal.ReadInt64(q, 8) / 1048576.0;
                    m.Dedikerat += Marshal.ReadInt64(q, 200) / 1048576.0;
                    m.Processer++;
                }
                int nasta = Marshal.ReadInt32(q);
                if (nasta == 0) break;
                p += nasta;
            }
        }
        finally { Marshal.FreeHGlobal(b); }
        return m;
    }

    public void Stang()
    {
        slut = true;
        foreach (IntPtr f in Fonster()) Win.PostMessage(f, 0x10, IntPtr.Zero, IntPtr.Zero);
        double t = Server.Nu() + 6000;
        while (Processer().Count > 0 && Server.Nu() < t) Thread.Sleep(30);
        int kvar = Processer().Count;
        if (kvar > 0) { Program.Logg(W.Namn + ": " + kvar + " processer avslutades med tvång efter 6 s"); Win.TerminateJobObject(Jobb, 0); Thread.Sleep(300); }
        Win.CloseHandle(Jobb);
        if (vakt != null) vakt.Join(1000);
    }
}

static class Program
{
    static string rot, arbete, utmapp;
    static Server server;
    static StreamWriter csv;
    static readonly List<Webblasare> alla = new List<Webblasare>();
    static int fro = 20261231;
    static bool tillatLast;
    static readonly CultureInfo C = CultureInfo.InvariantCulture;

    public static void Logg(string s) { Console.WriteLine(DateTime.Now.ToString("HH:mm:ss") + "  " + s); }

    static void Rad(string test, int varv, int ordning, Webblasare w, string matt, double varde, string enhet)
    {
        csv.WriteLine(string.Join(";", new[] { DateTime.Now.ToString("yyyy-MM-ddTHH:mm:ss", C), test, varv.ToString(C), ordning.ToString(C), w.Namn, w.Blockering ? "på" : "av", matt, varde.ToString("0.###", C), enhet, Win.Last() ? "låst" : "olåst" }));
        csv.Flush();
    }

    static int Main(string[] arg)
    {
        Console.OutputEncoding = Encoding.UTF8;
        Win.SetProcessDpiAwarenessContext(new IntPtr(-4));
        Win.timeBeginPeriod(1);
        rot = Path.GetFullPath(arg[0]);
        arbete = Path.Combine(rot, "arbete");
        utmapp = Path.GetFullPath(arg[1]);
        string[] tester = arg[2].Split(',');
        int varv = int.Parse(arg[3]);
        HashSet<string> med = new HashSet<string>(arg[4].Split(','));
        for (int i = 5; i < arg.Length; i++) if (arg[i] == "--tillat-last") tillatLast = true;
        Directory.CreateDirectory(utmapp);
        foreach (string rad in File.ReadAllLines(Path.Combine(arbete, "webblasare.txt")))
        {
            string[] f = rad.Split('\t');
            if (f.Length < 5 || !med.Contains(f[0])) continue;
            alla.Add(new Webblasare { Namn = f[0], Exe = f[1], Argument = f[2], Miljo = f[3].Replace("\\n", "\n"), Fro = f[4] });
        }
        string[] ytor = File.ReadAllLines(Path.Combine(rot, "www", "ytor.txt"));
        List<string> dolj = new List<string>(), synligt = new List<string>();
        foreach (string y in ytor) { if (y.StartsWith("dölj\t")) dolj.Add(y.Substring(5)); else if (y.StartsWith("visa\t")) synligt.Add(y.Substring(5)); }
        server = new Server(Path.Combine(rot, "www"), arbete, dolj.ToArray(), synligt.ToArray());
        server.Starta();
        string fil = Path.Combine(utmapp, "matningar.csv");
        bool ny = !File.Exists(fil);
        csv = new StreamWriter(fil, true, new UTF8Encoding(false));
        if (ny) csv.WriteLine("tid;test;varv;ordning;webblasare;blockering;matt;varde;enhet;skarm");
        try
        {
            foreach (string t in tester)
            {
                Logg("Test: " + t);
                if (t == "fro") Fro();
                else if (t == "prov") Prov();
                else if (t == "motor") Motor(varv);
                else if (t == "start") Varv(varv, false, StartTest);
                else if (t == "sidor") Varv(varv, true, SidTest);
                else if (t == "speedometer") Varv(varv, false, Speedometer);
                else if (t == "minne") MinnesTest(varv);
                else throw new Exception("Okänt test: " + t);
            }
        }
        catch (Exception e) { Logg("FEL: " + e); return 1; }
        finally { csv.Close(); }
        return 0;
    }

    static List<Webblasare> Uppstallning(bool bada)
    {
        List<Webblasare> l = new List<Webblasare>();
        foreach (Webblasare w in alla)
        {
            if (w.Namn == "Chrome") { l.Add(new Webblasare { Namn = w.Namn, Exe = w.Exe, Argument = w.Argument, Miljo = w.Miljo, Fro = w.Fro, Blockering = false }); continue; }
            l.Add(w);
            if (bada) l.Add(new Webblasare { Namn = w.Namn, Exe = w.Exe, Argument = w.Argument, Miljo = w.Miljo, Fro = w.Fro, Blockering = false });
        }
        return l;
    }

    static void Blanda<T>(IList<T> l, Random r) { for (int i = l.Count - 1; i > 0; i--) { int j = r.Next(i + 1); T t = l[i]; l[i] = l[j]; l[j] = t; } }

    delegate void Test(Webblasare w, int varv, int ordning, Random r);

    // Varv 0 är uppvärmning och räknas inte i rapporten. Ordningen blandas i varje varv, med fast frö.
    static void Varv(int varv, bool bada, Test test)
    {
        Random r = new Random(fro);
        for (int v = 0; v <= varv; v++)
        {
            List<Webblasare> l = Uppstallning(bada);
            Blanda(l, r);
            for (int i = 0; i < l.Count; i++)
            {
                for (int forsok = 1; ; forsok++)
                {
                    VantaPaLugn();
                    try { test(l[i], v, i, new Random(fro + v * 100 + i)); break; }
                    catch (Kasserad e)
                    {
                        Logg("Kasserad: " + l[i].Namn + ", " + e.Message);
                        if (forsok == 3) throw;
                    }
                }
            }
            Logg("  varv " + v + " av " + varv + " klart");
        }
    }

    sealed class Kasserad : Exception { public Kasserad(string s) : base(s) { } }

    static void VantaPaLugn()
    {
        bool sagt = false;
        while (!tillatLast && Win.Last())
        {
            if (!sagt) { Logg("Skärmen är låst. Väntar tills den låses upp."); sagt = true; }
            Thread.Sleep(2000);
        }
        double c = 100, slut = Server.Nu() + 20000;
        while (Server.Nu() < slut && (c = Win.CpuBelastning(400)) > 8) { }
        if (c > 8) Logg("  obs: " + c.ToString("0", C) + " % processorbelastning från annat");
    }

    static int nr;
    static string NyttId() { return Process.GetCurrentProcess().Id.ToString(C) + "-" + (++nr).ToString(C); }

    static string NyProfil(Webblasare w)
    {
        string p = Path.Combine(arbete, "profiler", w.Namn + "-" + (w.Blockering ? "pa" : "av") + "-" + NyttId());
        Directory.CreateDirectory(p);
        if (w.Fro != "" && Directory.Exists(w.Fro)) Kopiera(w.Fro, p);
        if (!w.Blockering) StangAvBlockering(w, p);
        return p;
    }

    // Blockeringen stängs av för testvärden på samma sätt som användaren gör med skölden i webbläsaren.
    static void StangAvBlockering(Webblasare w, string p)
    {
        if (w.Namn == "Brave")
        {
            Directory.CreateDirectory(Path.Combine(p, "Default"));
            File.WriteAllText(Path.Combine(p, "Default", "Preferences"), "{\"profile\":{\"content_settings\":{\"exceptions\":{\"braveShields\":{\"http://" + Server.Vard + ":" + Server.Port + ",*\":{\"setting\":2}}}}}}");
        }
        else if (w.Namn.StartsWith("Norr")) Databas.Satt(p, "exceptions", "[\"" + Server.Vard + "\"]");
    }

    static void Kopiera(string fran, string till)
    {
        foreach (string d in Directory.GetDirectories(fran, "*", SearchOption.AllDirectories)) Directory.CreateDirectory(till + d.Substring(fran.Length));
        foreach (string f in Directory.GetFiles(fran, "*", SearchOption.AllDirectories)) File.Copy(f, till + f.Substring(fran.Length), true);
    }

    static void TaBort(string p)
    {
        string bas = Path.Combine(arbete, "profiler") + "\\";
        if (!Path.GetFullPath(p).StartsWith(bas, StringComparison.OrdinalIgnoreCase)) throw new Exception("Vägrar ta bort " + p);
        string tillagg = Path.Combine(p, "Default", "Extensions");
        if (Directory.Exists(tillagg)) foreach (string d in Directory.GetDirectories(tillagg)) if (Path.GetFileName(d) != "Temp") Logg("OBS: tillägg installerat i testprofilen: " + Path.GetFileName(d));
        for (int i = 0; i < 10; i++) { try { Directory.Delete(p, true); return; } catch { Thread.Sleep(200); } }
        Logg("Kunde inte ta bort profilen " + p);
    }

    static string Sida(string sida, string id) { return "http://" + Server.Vard + ":" + Server.Port + "/" + sida + ".html?run=" + id; }

    static void Kontrollera(Rapport r, string vad)
    {
        if (r == null) throw new Kasserad("inget svar: " + vad);
        if (!tillatLast && Win.Last()) throw new Kasserad("skärmen låstes under mätningen");
        string s;
        if (!tillatLast && r.Data.TryGetValue("synlig", out s) && s != "visible") throw new Kasserad("fönstret var inte synligt");
    }

    const int X = 40, Y = 40, B = 1600, H = 1100;

    // Första starten sker med en ny profil, de tre följande med samma profil igen.
    static void StartTest(Webblasare w, int varv, int ordning, Random slump)
    {
        string profil = NyProfil(w);
        try
        {
            for (int i = 0; i < 4; i++)
            {
                if (i > 0) VantaPaLugn();
                string id = NyttId();
                server.NyKorning(id, new string[0]);
                Instans b = new Instans(w, profil, X, Y, B, H);
                try
                {
                    b.Oppna(Sida("start", id), false);
                    Rapport last = server.Vanta(id, "laddad", 1, 30000), ritad = server.Vanta(id, "klar", 1, 30000);
                    Kontrollera(last, "start"); Kontrollera(ritad, "start");
                    string prefix = i == 0 ? "forsta" : "upprepad";
                    Rad("start", varv, ordning, w, prefix + "_laddad", last.Tid - b.Start, "ms");
                    Rad("start", varv, ordning, w, prefix + "_ritad", ritad.Tid - b.Start, "ms");
                    Thread.Sleep(1500); // låter webbläsaren spara sin profil innan den stängs
                }
                finally { b.Stang(); }
            }
        }
        finally { TaBort(profil); }
    }

    static readonly string[] Sidor = { "text", "bilder", "js", "annonser" };

    static void SidTest(Webblasare w, int varv, int ordning, Random slump)
    {
        string profil = NyProfil(w), id = NyttId();
        // Först en gång var som uppvärmning, sedan tre gånger var i blandad ordning.
        List<string> matta = new List<string>();
        for (int i = 0; i < 3; i++) matta.AddRange(Sidor);
        Blanda(matta, slump);
        List<string> ko = new List<string>(Sidor); ko.AddRange(matta);
        List<string> url = ko.ConvertAll(delegate(string s) { return "/" + s + ".html?run=" + id; });
        server.NyKorning(id, url);
        Instans b = new Instans(w, profil, X, Y, B, H);
        try
        {
            b.Oppna(Sida("start", id), false);
            Kontrollera(server.Vanta(id, "klar", 1, 30000), "startsidan");
            List<string> rader = new List<string>();
            for (int i = 0; i < ko.Count; i++)
            {
                Rapport r = server.Vanta(id, "klar", i + 2, 30000);
                Kontrollera(r, ko[i]);
                if (r.Data["sida"] != ko[i]) throw new Kasserad("fel sida: " + r.Data["sida"]);
                if (i < Sidor.Length) continue;
                Rad("sidor", varv, ordning, w, ko[i] + "_load", r.Tal("last"), "ms");
                Rad("sidor", varv, ordning, w, ko[i] + "_klar", Math.Max(r.Tal("last"), r.Tal("arbete")), "ms");
                if (ko[i] == "annonser") Blockering(w, varv, ordning, r);
            }
        }
        finally { b.Stang(); TaBort(profil); }
    }

    static void Blockering(Webblasare w, int varv, int ordning, Rapport r)
    {
        HashSet<string> kom = new HashSet<string>(r.Traffar);
        int annons = 0, annonsKom = 0, akta = 0, aktaKom = 0;
        foreach (Anrop a in server.Lista)
        {
            if (a.Slag == "annons") { annons++; if (kom.Contains(a.Url)) annonsKom++; }
            else { akta++; if (kom.Contains(a.Url)) aktaKom++; }
        }
        Rad("blockering", varv, ordning, w, "annonsanrop_stoppade", 100.0 * (annons - annonsKom) / annons, "%");
        Rad("blockering", varv, ordning, w, "akta_anrop_stoppade", akta - aktaKom, "st");
        Rad("blockering", varv, ordning, w, "annonsytor_dolda", 100.0 * (1 - r.Tal("annonsytor_synliga") / r.Tal("annonsytor")), "%");
        Rad("blockering", varv, ordning, w, "innehall_dolt", r.Tal("innehall") - r.Tal("innehall_synligt"), "st");
        string fil = Path.Combine(utmapp, "anrop.csv");
        bool ny = !File.Exists(fil);
        using (StreamWriter f = new StreamWriter(fil, true, new UTF8Encoding(false)))
        {
            if (ny) f.WriteLine("varv;webblasare;blockering;slag;typ;kom_fram;adress");
            foreach (Anrop a in server.Lista) f.WriteLine(varv + ";" + w.Namn + ";" + (w.Blockering ? "på" : "av") + ";" + a.Slag + ";" + a.Typ + ";" + (kom.Contains(a.Url) ? 1 : 0) + ";" + a.Url);
        }
    }

    static void Speedometer(Webblasare w, int varv, int ordning, Random slump)
    {
        string profil = NyProfil(w), id = NyttId();
        server.NyKorning(id, new string[0]);
        Instans b = new Instans(w, profil, X, Y, B, H);
        try
        {
            b.Oppna(Sida("start", id), false);
            Kontrollera(server.Vanta(id, "klar", 1, 30000), "startsidan");
            Thread.Sleep(3000);
            b.Oppna("http://localhost:" + Server.Port + "/speedometer/index.html?startAutomatically&iterationCount=10&run=" + id, false);
            Rapport r = server.Vanta(id, "speedometer", 1, 300000);
            Kontrollera(r, "Speedometer");
            if (double.IsNaN(r.Tal("poang"))) throw new Kasserad("Speedometer gav inget resultat: " + r.Data["text"]);
            Rad("speedometer", varv, ordning, w, "poang", r.Tal("poang"), "poäng");
            Rad("speedometer", varv, ordning, w, "osakerhet", r.Tal("osakerhet"), "poäng");
        }
        finally { b.Stang(); TaBort(profil); }
    }

    static void LasMinne(Instans b, int varv, int ordning, string namn)
    {
        List<double> p = new List<double>(), d = new List<double>(), n = new List<double>();
        for (int i = 0; i < 5; i++) { Minne m = b.LasMinne(); p.Add(m.Privat); d.Add(m.Dedikerat); n.Add(m.Processer); if (i < 4) Thread.Sleep(500); }
        p.Sort(); d.Sort(); n.Sort();
        Rad("minne", varv, ordning, b.W, namn + "_ram", p[2], "MB");
        Rad("minne", varv, ordning, b.W, namn + "_reserverat", d[2], "MB");
        Rad("minne", varv, ordning, b.W, namn + "_processer", n[2], "st");
    }

    // Filtermotorerna för sig, i var sitt litet program med samma listor och samma adresser.
    static void Motor(int varv)
    {
        string m = Path.Combine(arbete, "motor"), adresser = Path.Combine(m, "adresser.txt"), suffix = Path.Combine(rot, "..", "norr", "data", "public_suffix_list.txt");
        string rust = Path.Combine(rot, "..", "facit", "rust", "target", "release", "norr-facit.exe"), blood = Path.Combine(m, "facit-blood.exe");
        if (!File.Exists(rust) || !File.Exists(blood)) throw new Exception("Bygg först norr-facit (cargo build --release i facit\\rust) och facit-blood.exe (se facit\\spara.py)");
        string listor = "";
        foreach (string l in new[] { "easylist", "easyprivacy", "swedish", "ublock-filters", "ublock-privacy", "ublock-unbreak" }) listor += " \"" + Path.Combine(arbete, "fro", "norr-listor", l + ".txt") + "\"";
        string mr = Path.Combine(m, "motor-rust.dat"), mb = Path.Combine(m, "motor-blood.dat"), a = " \"" + adresser + "\" ";
        if (!File.Exists(adresser)) Kor(rust, "adresser" + a + "120000" + listor);
        Kor(rust, "bygg \"" + mr + "\"" + listor);
        Kor(blood, "bygg \"" + suffix + "\" \"" + mb + "\"" + listor);
        string sr = Path.Combine(m, "svar-rust.txt"), sb = Path.Combine(m, "svar-blood.txt");
        Kor(rust, "svar" + a + "\"" + sr + "\"" + listor);
        Kor(blood, "svar \"" + mb + "\"" + a + "\"" + sb + "\"");
        string[] r = File.ReadAllLines(sr), b = File.ReadAllLines(sb);
        int olika = Math.Abs(r.Length - b.Length);
        for (int i = 0; i < Math.Min(r.Length, b.Length); i++) if (r[i] != b[i]) olika++;
        Logg("  " + r.Length + " adresser, " + olika + " olika svar");
        Webblasare wr = new Webblasare { Namn = "Norr" }, wb = new Webblasare { Namn = "Norr-Blood" };
        Rad("motor", 1, 0, wb, "adresser", r.Length, "st");
        Rad("motor", 1, 0, wb, "olika_svar", olika, "st");
        Random slump = new Random(fro);
        for (int v = 0; v <= varv; v++)
        {
            VantaPaLugn();
            bool forst = slump.Next(2) == 0;
            for (int i = 0; i < 2; i++)
            {
                bool arRust = (i == 0) == forst;
                Webblasare w = arRust ? wr : wb;
                List<double> tider = new List<double>();
                foreach (string rad in Kor(arRust ? rust : blood, "matning" + a + "3 " + (arRust ? "" : "\"" + suffix + "\"") + listor))
                {
                    string[] f = rad.Split(';');
                    if (f[0] == "adress_ns") tider.Add(double.Parse(f[1], C) / 1000);
                    else if (f[0] == "inlasning_text_us") Rad("motor", v, i, w, "listor_fran_text", double.Parse(f[1], C) / 1000, "ms");
                    else if (f[0] == "inlasning_fardig_us") Rad("motor", v, i, w, "fardigt_index", double.Parse(f[1], C) / 1000, "ms");
                    else if (f[0] == "motor_byte") Rad("motor", v, i, w, "index_storlek", double.Parse(f[1], C) / 1048576, "MB");
                }
                Rad("motor", v, i, w, "forsta_genomgangen", tider[0], "µs per adress");
                Rad("motor", v, i, w, "tid_per_adress", tider[tider.Count - 1], "µs per adress");
                using (Process p = Process.Start(new ProcessStartInfo(arRust ? rust : blood, "vila \"" + (arRust ? mr : mb) + "\"" + a) { UseShellExecute = false, RedirectStandardOutput = true, RedirectStandardInput = true }))
                {
                    string svar = p.StandardOutput.ReadLine();
                    if (svar == null || !svar.StartsWith("redo")) throw new Exception("vila: " + svar);
                    Thread.Sleep(300);
                    p.Refresh();
                    Rad("motor", v, i, w, "privat_minne", p.PrivateMemorySize64 / 1048576.0, "MB");
                    Rad("motor", v, i, w, "arbetsmangd", p.WorkingSet64 / 1048576.0, "MB");
                    p.StandardInput.Close();
                    p.WaitForExit();
                }
            }
        }
    }

    static List<string> Kor(string exe, string arg)
    {
        using (Process p = Process.Start(new ProcessStartInfo(exe, arg) { UseShellExecute = false, RedirectStandardOutput = true }))
        {
            List<string> ut = new List<string>();
            for (string rad; (rad = p.StandardOutput.ReadLine()) != null; ) ut.Add(rad);
            p.WaitForExit();
            if (p.ExitCode != 0) throw new Exception(Path.GetFileName(exe) + " gav kod " + p.ExitCode + ": " + string.Join(" ", ut.ToArray()));
            return ut;
        }
    }

    // Alla webbläsare är öppna samtidigt i varsin ruta, så att de delar på fem minuters vila.
    static void MinnesTest(int varv)
    {
        string[] flikar = { "text", "bilder", "js", "annonser", "text", "bilder", "js", "annonser", "text" };
        Random r = new Random(fro + 7);
        for (int v = 1; v <= varv; v++)
        {
            VantaPaLugn();
            List<Webblasare> l = Uppstallning(false);
            Blanda(l, r);
            List<Instans> oppna = new List<Instans>();
            try
            {
                for (int i = 0; i < l.Count; i++)
                {
                    Instans b = new Instans(l[i], NyProfil(l[i]), 10 + (i % 2) * 1270, 10 + (i / 2) * 690, 1260, 680);
                    oppna.Add(b);
                    string id = NyttId();
                    server.NyKorning(id, new string[0]);
                    b.Oppna(Sida("text", id), false);
                    Kontrollera(server.Vanta(id, "klar", 1, 30000), "första fliken");
                    Thread.Sleep(10000);
                    LasMinne(b, v, i, "1flik");
                    for (int f = 0; f < flikar.Length; f++)
                    {
                        string fid = NyttId();
                        server.NyKorning(fid, new string[0]);
                        b.Oppna(Sida(flikar[f], fid), false);
                        if (server.Vanta(fid, "klar", 1, 30000) == null) throw new Exception(l[i].Namn + ": flik " + (f + 2) + " svarade inte");
                    }
                    Thread.Sleep(10000);
                    LasMinne(b, v, i, "10flikar");
                }
                Thread.Sleep(240000);
                double[] c = new double[oppna.Count];
                double t = Server.Nu();
                for (int i = 0; i < c.Length; i++) c[i] = oppna[i].Cpu();
                Thread.Sleep(60000);
                double tid = Server.Nu() - t;
                for (int i = 0; i < c.Length; i++) Rad("vila", v, i, oppna[i].W, "cpu_10flikar", 100.0 * (oppna[i].Cpu() - c[i]) / tid, "% av en kärna");
                for (int i = 0; i < c.Length; i++) LasMinne(oppna[i], v, i, "10flikar_vila");
                if (!tillatLast && Win.Last()) Logg("  obs: skärmen låstes under vilan");
            }
            finally { foreach (Instans b in oppna) { b.Stang(); TaBort(b.Profil); } }
            Logg("  varv " + v + " av " + varv + " klart");
        }
    }

    // Hämtar blockeringslistorna en gång till testprofiler som sedan kopieras. Det är det enda steget som använder internet.
    static void Fro()
    {
        foreach (Webblasare w in alla)
        {
            if (w.Fro == "" || w.Namn == "Chrome") continue;
            string klar = Path.Combine(w.Fro, "klar.txt");
            if (File.Exists(klar)) { Logg(w.Namn + ": listor finns redan"); continue; }
            if (w.Namn.StartsWith("Norr")) { NorrFro(w); File.WriteAllText(klar, DateTime.Now.ToString("s", C)); continue; }
            string p = Path.Combine(arbete, "profiler", w.Namn + "-fro-" + NyttId());
            Directory.CreateDirectory(p);
            string id = NyttId();
            server.NyKorning(id, new string[0]);
            Instans b = new Instans(w, p, X, Y, B, H);
            bool ok = false;
            try
            {
                b.Oppna(Sida("start", id), true);
                double slut = Server.Nu() + 240000;
                long forra = -1; int lika = 0;
                while (Server.Nu() < slut && !ok)
                {
                    Thread.Sleep(5000);
                    long n = 0; int antal = 0;
                    foreach (string f in Listor(w, p)) { try { n += new FileInfo(f).Length; antal++; } catch { } }
                    lika = n > 0 && n == forra ? lika + 1 : 0;
                    forra = n;
                    Logg("  " + w.Namn + ": " + antal + " listfiler, " + n / 1024 + " kB");
                    ok = lika >= 6;
                }
            }
            finally { b.Stang(); }
            if (!ok) throw new Exception(w.Namn + ": listorna kom inte");
            foreach (string f in Listor(w, p))
            {
                string till = w.Fro + f.Substring(p.Length);
                Directory.CreateDirectory(Path.GetDirectoryName(till));
                File.Copy(f, till, true);
            }
            File.WriteAllText(klar, DateTime.Now.ToString("s", C));
            TaBort(p);
        }
    }

    // Båda Norr-versionerna får samma sex listor, som Norr i Rust hämtade första gången. Var och en gör
    // sitt eget index av dem. Profilen har dessutom en databas där hämtning av nya listor är avstängd.
    // Allt annat, som webbmotorns filer, saknas och görs vid första starten.
    static void NorrFro(Webblasare w)
    {
        string listor = Path.Combine(arbete, "fro", "norr-listor"), filter = Path.Combine(w.Fro, "filters");
        if (!Directory.Exists(listor)) throw new Exception("Filterlistorna saknas i " + listor + ". Starta Norr i Rust en gång med en tom profil (NORR_PROFILE) och kopiera dess mapp filters dit.");
        Directory.CreateDirectory(filter);
        if (w.Namn == "Norr") Kopiera(listor, filter);
        else
        {
            using (Process p = Process.Start(new ProcessStartInfo(w.Exe, "--build-filters \"" + listor + "\" \"" + Path.Combine(filter, "filter-1.dat") + "\"") { UseShellExecute = false }))
            {
                p.WaitForExit();
                if (p.ExitCode != 0) throw new Exception("Filterlistorna gick inte att bygga");
            }
            long nu = (long)(DateTime.UtcNow - new DateTime(1970, 1, 1)).TotalMilliseconds;
            File.WriteAllText(Path.Combine(filter, "status.json"), "{\"updated\":" + nu.ToString(C) + ",\"names\":[],\"ids\":[\"easylist\",\"easyprivacy\",\"ublock-filters\",\"ublock-privacy\",\"ublock-unbreak\",\"swedish\"],\"error\":null,\"file\":\"filter-1.dat\"}");
        }
        string profil = Path.Combine(arbete, "profiler", w.Namn + "-fro-" + NyttId()), id = NyttId();
        Kopiera(w.Fro, Directory.CreateDirectory(profil).FullName);
        server.NyKorning(id, new string[0]);
        Instans b = new Instans(w, profil, X, Y, B, H);
        try
        {
            b.Oppna(Sida("start", id), false);
            if (server.Vanta(id, "laddad", 1, 30000) == null) throw new Exception(w.Namn + " startade inte");
        }
        finally { b.Stang(); }
        File.Copy(Path.Combine(profil, "norr.sqlite3"), Path.Combine(w.Fro, "norr.sqlite3"), true);
        Databas.Satt(w.Fro, "filter_updates", "false");
        TaBort(profil);
        Logg(w.Namn + ": testprofilen är klar");
    }

    static IEnumerable<string> Listor(Webblasare w, string p)
    {
        List<string> ut = new List<string>();
        foreach (string d in Directory.GetDirectories(p))
        {
            string[] list = Directory.GetFiles(d, "list*.txt", SearchOption.AllDirectories);
            string[] res = Directory.GetFiles(d, "resources.json", SearchOption.AllDirectories);
            string[] kat = Directory.GetFiles(d, "list_catalog.json", SearchOption.AllDirectories);
            if (list.Length + res.Length + kat.Length > 0) ut.AddRange(Directory.GetFiles(d, "*", SearchOption.AllDirectories));
        }
        return ut;
    }

    // Kort provkörning med skärmbilder av testsidorna, för att se att allt fungerar.
    static void Prov()
    {
        foreach (Webblasare w in Uppstallning(true))
        {
            string profil = NyProfil(w), id = NyttId();
            List<string> url = new List<string>();
            foreach (string s in Sidor) url.Add("/" + s + ".html?run=" + id);
            server.NyKorning(id, url);
            Instans b = new Instans(w, profil, X, Y, B, H);
            try
            {
                b.Oppna(Sida("start", id), false);
                Rapport a = server.Vanta(id, "laddad", 1, 30000);
                Logg(w.Namn + " blockering " + (w.Blockering ? "på" : "av") + ": start " + (a == null ? "inget svar" : (a.Tid - b.Start).ToString("0", C) + " ms"));
                for (int i = 0; i < 5; i++)
                {
                    Rapport r = server.Vanta(id, "klar", i + 1, 20000);
                    if (r == null) { Logg("  inget svar på sida " + i); break; }
                    Logg("  " + r.Data["sida"] + ": load " + r.Tal("last").ToString("0", C) + ", klar " + Math.Max(r.Tal("last"), r.Tal("arbete")).ToString("0", C) + " ms, yta " + r.Data["bredd"] + "x" + r.Data["hojd"] + ", " + r.Data["synlig"]);
                    if (i == 4)
                    {
                        Blockering(w, 0, 0, r);
                        HashSet<string> kom = new HashSet<string>(r.Traffar);
                        int an = 0, ak = 0;
                        foreach (Anrop x in server.Lista) if (kom.Contains(x.Url)) { if (x.Slag == "annons") an++; else ak++; }
                        Logg("  annonsanrop fram: " + an + ", äkta fram: " + ak + ", synliga annonsytor: " + r.Data["annonsytor_synliga"] + " av " + r.Data["annonsytor"] + ", synligt innehåll: " + r.Data["innehall_synligt"] + " av " + r.Data["innehall"]);
                    }
                }
                Minne m = b.LasMinne();
                Logg("  minne " + m.Privat.ToString("0", C) + " MB i " + m.Processer + " processer, processortid " + b.Cpu().ToString("0", C) + " ms");
                if (!Win.Last())
                {
                    foreach (IntPtr f in b.Fonster())
                    {
                        Win.RECT q; Win.GetWindowRect(f, out q);
                        using (Bitmap bild = new Bitmap(q.r - q.l, q.b - q.t))
                        {
                            using (Graphics g = Graphics.FromImage(bild)) g.CopyFromScreen(q.l, q.t, 0, 0, bild.Size);
                            bild.Save(Path.Combine(utmapp, "prov-" + w.Namn + "-" + (w.Blockering ? "pa" : "av") + ".png"), ImageFormat.Png);
                        }
                        break;
                    }
                }
            }
            finally { b.Stang(); TaBort(profil); }
        }
    }
}
