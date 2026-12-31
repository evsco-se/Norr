// Lokal testserver. Den svarar för alla värdnamn, eftersom webbläsarna startas med en regel som skickar
// all trafik till den här datorn. Då kan annonsadresserna vara verkliga utan att något lämnar datorn.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Drawing.Imaging;
using System.Globalization;
using System.IO;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Threading;

public sealed class Rapport
{
    public double Tid;
    public string Steg;
    public Dictionary<string, string> Data;
    public List<string> Traffar;
    public double Tal(string namn)
    {
        string v; double d;
        if (!Data.TryGetValue(namn, out v) || !double.TryParse(v, NumberStyles.Float, CultureInfo.InvariantCulture, out d)) return double.NaN;
        return d;
    }
}

public sealed class Anrop
{
    public string Slag;   // annons eller akta
    public string Typ;    // script, image, iframe, xhr, css
    public string Url;
}

public sealed class Server
{
    public const int Port = 8765;
    // Sidorna ligger inte på localhost, för där stänger EasyList av sina regler för dolda annonsytor.
    public const string Vard = "tidningen.test";
    public const int Fordrojning = 25; // ms för anrop till andra värdar, så att de liknar ett nära CDN
    // localhost provas först som IPv6 i Windows. Utan den lyssnaren väntar varje ny anslutning i onödan.
    readonly TcpListener lyssnare = new TcpListener(IPAddress.Loopback, Port), lyssnare6 = new TcpListener(IPAddress.IPv6Loopback, Port);
    readonly string www, speedometer;
    readonly Dictionary<string, byte[]> filer = new Dictionary<string, byte[]>();
    readonly Dictionary<string, Anrop> anrop = new Dictionary<string, Anrop>();
    public readonly List<Anrop> Lista = new List<Anrop>();
    readonly Dictionary<string, Queue<string>> nasta = new Dictionary<string, Queue<string>>();
    readonly Dictionary<string, List<Rapport>> rapporter = new Dictionary<string, List<Rapport>>();
    readonly List<string> traffar = new List<string>();
    readonly object las = new object();
    readonly byte[] gif = Convert.FromBase64String("R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7");

    public static double Nu() { return Stopwatch.GetTimestamp() * 1000.0 / Stopwatch.Frequency; }

    public Server(string wwwMapp, string arbete, string[] dolj, string[] synligt)
    {
        www = Path.GetFullPath(wwwMapp);
        speedometer = Path.GetFullPath(Path.Combine(arbete, "speedometer"));
        foreach (string rad in File.ReadAllLines(Path.Combine(www, "anrop.txt")))
        {
            string[] f = rad.Split('\t');
            if (f.Length != 3) continue;
            Anrop a = new Anrop { Slag = f[0], Typ = f[1], Url = f[2] };
            Lista.Add(a);
            anrop[a.Url] = a;
        }
        foreach (string fil in Directory.GetFiles(www))
        {
            string namn = Path.GetFileName(fil);
            byte[] data = File.ReadAllBytes(fil);
            if (namn.EndsWith(".html")) data = Encoding.UTF8.GetBytes(Fyll(Encoding.UTF8.GetString(data), dolj, synligt));
            filer["/" + namn] = data;
        }
        filer["/gen/bibliotek.js"] = Encoding.UTF8.GetBytes(Testdata.Bibliotek());
        for (int i = 0; i < 60; i++) filer["/gen/bild" + i + ".jpg"] = Testdata.Bild(i);
    }

    string Fyll(string html, string[] dolj, string[] synligt)
    {
        if (html.Contains("<!--TEXT-->")) html = html.Replace("<!--TEXT-->", Testdata.Text(180, 1));
        if (html.Contains("<!--TEXTKORT-->")) html = html.Replace("<!--TEXTKORT-->", Testdata.Text(25, 2));
        StringBuilder s = new StringBuilder();
        for (int i = 0; i < 60; i++) s.Append("<img src=\"gen/bild" + i + ".jpg\" width=\"1200\" height=\"800\" alt=\"\">\n");
        html = html.Replace("<!--BILDER-->", s.ToString());
        s.Length = 0;
        StringBuilder xhr = new StringBuilder();
        foreach (Anrop a in Lista)
        {
            string u = a.Url.Replace("&", "&amp;").Replace("\"", "&quot;");
            if (a.Typ == "script") s.Append("<script async src=\"" + u + "\"></script>\n");
            else if (a.Typ == "image") s.Append("<img src=\"" + u + "\" width=\"1\" height=\"1\" alt=\"\">\n");
            else if (a.Typ == "iframe") s.Append("<iframe src=\"" + u + "\" width=\"300\" height=\"60\"></iframe>\n");
            else if (a.Typ == "css") s.Append("<link rel=\"stylesheet\" href=\"" + u + "\">\n");
            else xhr.Append((xhr.Length > 0 ? "," : "") + "\"" + a.Url.Replace("\\", "\\\\").Replace("\"", "\\\"") + "\"");
        }
        s.Append("<script>window.matarbete = Promise.all([" + xhr + "].map(function (u) { return fetch(u, { cache: 'no-store' }).then(function (r) { return r.text(); }).catch(function () {}); }));</script>\n");
        html = html.Replace("<!--ANROP-->", s.ToString());
        html = html.Replace("<!--DOLJ-->", Ytor(dolj, "data-dolj")).Replace("<!--SYNLIGT-->", Ytor(synligt, "data-synligt"));
        return html;
    }

    static string Ytor(string[] namn, string attribut)
    {
        StringBuilder s = new StringBuilder();
        foreach (string n in namn)
            s.Append("<div " + attribut + " " + (n[0] == '#' ? "id" : "class") + "=\"" + n.Substring(1) + "\"><p>Yta " + n.Substring(1) + "</p></div>\n");
        return s.ToString();
    }

    public void Starta() { Lyssna(lyssnare); Lyssna(lyssnare6); }

    void Lyssna(TcpListener l)
    {
        l.Start(512);
        Thread t = new Thread(delegate()
        {
            while (true)
            {
                TcpClient k;
                try { k = l.AcceptTcpClient(); } catch { return; }
                Thread b = new Thread(delegate() { try { Betjana(k); } catch { } finally { k.Close(); } }, 256 * 1024);
                b.IsBackground = true;
                b.Start();
            }
        });
        t.IsBackground = true;
        t.Priority = ThreadPriority.AboveNormal;
        t.Start();
    }

    // Lägger upp en körning: sidorna besöks i ordning och varje sida rapporterar själv.
    public void NyKorning(string id, IEnumerable<string> sidor)
    {
        lock (las) { nasta[id] = new Queue<string>(sidor); rapporter[id] = new List<Rapport>(); }
    }

    public Rapport Vanta(string id, string steg, int nummer, int ms)
    {
        double slut = Nu() + ms;
        lock (las)
        {
            while (true)
            {
                int n = 0;
                foreach (Rapport r in rapporter[id]) if (r.Steg == steg && ++n == nummer) return r;
                int kvar = (int)(slut - Nu());
                if (kvar <= 0) return null;
                Monitor.Wait(las, kvar);
            }
        }
    }

    void Betjana(TcpClient k)
    {
        k.NoDelay = true;
        NetworkStream s = k.GetStream();
        s.ReadTimeout = 120000;
        byte[] buf = new byte[65536];
        int fyllt = 0;
        while (true)
        {
            int slut;
            while ((slut = Huvudslut(buf, fyllt)) < 0)
            {
                if (fyllt == buf.Length) return;
                int n = s.Read(buf, fyllt, buf.Length - fyllt);
                if (n <= 0) return;
                if (fyllt == 0 && buf[0] == 0x16) return; // TLS: bakgrundstrafik från webbläsaren, som inte ska ut på nätet
                fyllt += n;
            }
            double tid = Nu();
            string huvud = Encoding.ASCII.GetString(buf, 0, slut);
            string[] rader = huvud.Split(new[] { "\r\n" }, StringSplitOptions.None);
            string[] forsta = rader[0].Split(' ');
            if (forsta.Length < 2) return;
            string vard = "", ursprung = "*";
            int langd = 0;
            foreach (string rad in rader)
            {
                if (rad.StartsWith("Host:", StringComparison.OrdinalIgnoreCase)) vard = rad.Substring(5).Trim();
                else if (rad.StartsWith("Content-Length:", StringComparison.OrdinalIgnoreCase)) int.TryParse(rad.Substring(15).Trim(), out langd);
                else if (rad.StartsWith("Origin:", StringComparison.OrdinalIgnoreCase)) ursprung = rad.Substring(7).Trim();
            }
            if (langd < 0 || langd > buf.Length) return;
            int kvar = fyllt - slut - langd;
            while (kvar < 0) // kroppen läses och kastas; all data ligger i adressen
            {
                int n = s.Read(buf, 0, Math.Min(buf.Length, -kvar));
                if (n <= 0) return;
                kvar += n;
                fyllt = 0;
            }
            if (fyllt > 0 && kvar > 0) Buffer.BlockCopy(buf, fyllt - kvar, buf, 0, kvar);
            fyllt = kvar;
            Svara(s, vard, forsta[1], forsta[0], ursprung, tid);
        }
    }

    static int Huvudslut(byte[] b, int n)
    {
        for (int i = 3; i < n; i++) if (b[i] == 10 && b[i - 1] == 13 && b[i - 2] == 10 && b[i - 3] == 13) return i + 1;
        return -1;
    }

    void Svara(NetworkStream s, string vard, string mal, string metod, string ursprung, double tid)
    {
        if (vard == "localhost:" + Port || vard == Vard + ":" + Port) { Lokalt(s, mal, tid); return; }
        Anrop a;
        string url = "http://" + vard + mal;
        if (!anrop.TryGetValue(url, out a)) { Skicka(s, 404, "text/plain", new byte[0], "no-store", ursprung); return; }
        if (metod != "OPTIONS") lock (las) traffar.Add(url);
        Thread.Sleep(Fordrojning);
        string typ = a.Typ;
        if (typ == "script") Skicka(s, 200, "text/javascript", Encoding.UTF8.GetBytes(Testdata.Annonskript), "no-store", ursprung);
        else if (typ == "image") Skicka(s, 200, "image/gif", gif, "no-store", ursprung);
        else if (typ == "iframe") Skicka(s, 200, "text/html; charset=utf-8", Encoding.UTF8.GetBytes("<!doctype html><title>ram</title><body style=\"font:12px sans-serif\">Innehåll i ram"), "no-store", ursprung);
        else if (typ == "css") Skicka(s, 200, "text/css", Encoding.UTF8.GetBytes(".tredje{color:#333}"), "no-store", ursprung);
        else Skicka(s, 200, "application/json", Encoding.UTF8.GetBytes("{\"ok\":true}"), "no-store", ursprung);
    }

    void Lokalt(NetworkStream s, string mal, double tid)
    {
        int q = mal.IndexOf('?');
        string vag = q < 0 ? mal : mal.Substring(0, q);
        if (vag.StartsWith("/h/"))
        {
            Dictionary<string, string> d = Fraga(q < 0 ? "" : mal.Substring(q + 1));
            string id, svar = "";
            d.TryGetValue("run", out id);
            lock (las)
            {
                List<Rapport> lista;
                if (id != null && rapporter.TryGetValue(id, out lista))
                {
                    lista.Add(new Rapport { Tid = tid, Steg = vag.Substring(3), Data = d, Traffar = new List<string>(traffar) });
                    if (vag == "/h/klar" && nasta[id].Count > 0) svar = nasta[id].Dequeue();
                    Monitor.PulseAll(las);
                }
            }
            Skicka(s, 200, "text/plain; charset=utf-8", Encoding.UTF8.GetBytes(svar), "no-store", "*");
            return;
        }
        if (vag == "/annonser.html") lock (las) traffar.Clear();
        if (vag.StartsWith("/speedometer/")) { Speedometer(s, vag.Substring(13)); return; }
        byte[] data;
        if (!filer.TryGetValue(vag, out data)) { Skicka(s, 404, "text/plain", new byte[0], "no-store", "*"); return; }
        Skicka(s, 200, Slag(vag), data, "no-store", "*");
    }

    void Speedometer(NetworkStream s, string rel)
    {
        if (rel == "" || rel.EndsWith("/")) rel += "index.html";
        byte[] data;
        lock (filer)
        {
            if (!filer.TryGetValue("/speedometer/" + rel, out data))
            {
                string fil = Path.GetFullPath(Path.Combine(speedometer, Uri.UnescapeDataString(rel).Replace('/', '\\')));
                if (!fil.StartsWith(speedometer + "\\", StringComparison.OrdinalIgnoreCase) || !File.Exists(fil)) data = null;
                else
                {
                    data = File.ReadAllBytes(fil);
                    if (rel == "index.html") // enda ändringen i Speedometer: en rad som skickar resultatet till servern
                        data = Encoding.UTF8.GetBytes(Encoding.UTF8.GetString(data).Replace("</body>", "<script>" + Testdata.SpeedometerRapport + "</script></body>"));
                    filer["/speedometer/" + rel] = data;
                }
            }
        }
        if (data == null) { Program.Logg("Saknas i Speedometer: " + rel); Skicka(s, 404, "text/plain", new byte[0], "no-store", "*"); }
        else Skicka(s, 200, Slag(rel), data, "max-age=3600", "*");
    }

    static string Slag(string vag)
    {
        switch (Path.GetExtension(vag).ToLowerInvariant())
        {
            case ".html": return "text/html; charset=utf-8";
            case ".js": case ".mjs": return "text/javascript; charset=utf-8";
            case ".css": return "text/css; charset=utf-8";
            case ".json": return "application/json";
            case ".svg": return "image/svg+xml";
            case ".png": return "image/png";
            case ".jpg": return "image/jpeg";
            case ".woff2": return "font/woff2";
            case ".woff": return "font/woff";
            default: return "application/octet-stream";
        }
    }

    static Dictionary<string, string> Fraga(string q)
    {
        Dictionary<string, string> d = new Dictionary<string, string>();
        foreach (string del in q.Split('&'))
        {
            int l = del.IndexOf('=');
            if (l > 0) d[Uri.UnescapeDataString(del.Substring(0, l))] = Uri.UnescapeDataString(del.Substring(l + 1).Replace('+', ' '));
        }
        return d;
    }

    static void Skicka(NetworkStream s, int kod, string typ, byte[] data, string cache, string ursprung)
    {
        string h = "HTTP/1.1 " + kod + (kod == 200 ? " OK" : " Not Found") + "\r\nContent-Type: " + typ + "\r\nContent-Length: " + data.Length +
            "\r\nCache-Control: " + cache + "\r\nAccess-Control-Allow-Origin: " + ursprung + "\r\nAccess-Control-Allow-Headers: *\r\nConnection: keep-alive\r\n\r\n";
        byte[] hb = Encoding.ASCII.GetBytes(h);
        byte[] allt = new byte[hb.Length + data.Length];
        Buffer.BlockCopy(hb, 0, allt, 0, hb.Length);
        Buffer.BlockCopy(data, 0, allt, hb.Length, data.Length);
        s.Write(allt, 0, allt.Length);
    }
}

// Allt innehåll skapas med fasta frön, så att det blir likadant varje gång och inga stora filer behöver ligga i Git.
public static class Testdata
{
    static readonly string[] Ord = ("en att det som på är av för med den till inte har de ett om han men var jag sig från vi så kan när år under också efter eller nu sin där vid mot ska skulle kommer ut får finns vara hade alla andra mycket än här då sedan över bara blir upp även vad två vill några mellan samma nya första dag tid hus skog vatten bro väg stad ljus karta sten fjäll berg sjö båt tåg spår plan mätning rapport resultat försök").Split(' ');

    // Skriptet som annonsanropen svarar med: lite arbete och en ruta, som ett vanligt annonsskript.
    public const string Annonskript = "(function(){var s=performance.now(),x=0;while(performance.now()-s<4)x+=Math.sqrt(x+1);var d=document.createElement('div');d.className='annonsyta';d.textContent='Reklam';(document.body||document.documentElement).appendChild(d);})();";

    public const string SpeedometerRapport = "(function(){var k=new URLSearchParams(location.search).get('run');if(!k)return;var t=setInterval(function(){var fel=document.getElementById('result-number').textContent;var m=globalThis.benchmarkClient&&benchmarkClient.metrics;if(location.hash!=='#summary'||!fel)return;clearInterval(t);var p=new URLSearchParams({run:k,poang:m&&m.Score?m.Score.mean:'',osakerhet:m&&m.Score?m.Score.delta:'',text:fel,bredd:innerWidth,hojd:innerHeight,synlig:document.visibilityState});fetch('/h/speedometer?'+p,{method:'POST'});},500);})();";

    public static string Text(int stycken, int fro)
    {
        Random r = new Random(fro);
        StringBuilder s = new StringBuilder();
        for (int i = 0; i < stycken; i++)
        {
            if (i % 12 == 0) s.Append("<h2>Rubrik " + (i / 12 + 1) + "</h2>\n");
            s.Append("<p>");
            int n = 50 + r.Next(60);
            for (int j = 0; j < n; j++) s.Append((j > 0 ? " " : "") + (j % 23 == 22 ? "<a href=\"#a\">" + Ord[r.Next(Ord.Length)] + "</a>" : Ord[r.Next(Ord.Length)]));
            s.Append(".</p>\n");
        }
        return s.ToString();
    }

    // Ungefär 1 MB JavaScript, som ett vanligt ramverkspaket. En del av funktionerna körs.
    public static string Bibliotek()
    {
        StringBuilder s = new StringBuilder("var bibliotek=(function(){'use strict';var f=[];\n");
        for (int i = 0; i < 4200; i++)
            s.Append("f.push(function modul" + i + "(a,b){var r={namn:'modul" + i + "',v:a*" + (i % 97 + 1) + "+b};for(var i=0;i<" + (i % 13 + 3) + ";i++){r.v=(r.v*31+i)%1000003;if(r.v%7===" + i % 7 + "){r.v+=r.namn.length}else{r.v^=" + i % 255 + "}}return r.v});\n");
        s.Append("return{kor:function(){var s=0;for(var i=0;i<f.length;i+=2)s=(s+f[i](i,s))%1000003;return s}}})();");
        return s.ToString();
    }

    public static byte[] Bild(int nr)
    {
        Random r = new Random(1000 + nr);
        using (Bitmap b = new Bitmap(1200, 800, PixelFormat.Format24bppRgb))
        {
            using (Graphics g = Graphics.FromImage(b))
            {
                g.Clear(Color.FromArgb(r.Next(256), r.Next(256), r.Next(256)));
                for (int i = 0; i < 260; i++)
                    using (SolidBrush p = new SolidBrush(Color.FromArgb(120, r.Next(256), r.Next(256), r.Next(256))))
                        g.FillEllipse(p, r.Next(-100, 1200), r.Next(-100, 800), r.Next(20, 260), r.Next(20, 260));
            }
            using (MemoryStream m = new MemoryStream()) { b.Save(m, ImageFormat.Jpeg); return m.ToArray(); }
        }
    }
}
