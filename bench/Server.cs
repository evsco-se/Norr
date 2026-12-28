using System; using System.IO; using System.Net; using System.Text; using System.Threading; using System.Collections.Generic; using System.Diagnostics;
public class BenchEvent { public string Run; public string Name; public string Body; public double Time; }
public class BenchServer {
  HttpListener l = new HttpListener(); string root; List<BenchEvent> events = new List<BenchEvent>(); Dictionary<string,string> cmds = new Dictionary<string,string>();
  Dictionary<string,byte[]> cache = new Dictionary<string,byte[]>();
  public static double Now() { return Stopwatch.GetTimestamp() * 1000.0 / Stopwatch.Frequency; }
  public BenchServer(string wwwRoot, int port) {
    root = Path.GetFullPath(wwwRoot);
    foreach (string f in Directory.GetFiles(root, "*", SearchOption.AllDirectories)) cache["/" + f.Substring(root.Length).TrimStart('\\','/').Replace('\\','/')] = File.ReadAllBytes(f);
    l.Prefixes.Add("http://localhost:" + port + "/"); l.Start();
    Thread t = new Thread(Loop); t.IsBackground = true; t.Start();
  }
  void Loop() { while (l.IsListening) { try { HttpListenerContext c = l.GetContext(); ThreadPool.QueueUserWorkItem(Handle, c); } catch { return; } } }
  void Handle(object o) {
    double now = Now(); HttpListenerContext c = (HttpListenerContext)o;
    try {
      string p = c.Request.Url.AbsolutePath, run = c.Request.QueryString["run"] ?? "", type = "text/plain"; byte[] b = new byte[0];
      if (p == "/event") {
        string body; using (StreamReader r = new StreamReader(c.Request.InputStream, Encoding.UTF8)) body = r.ReadToEnd();
        BenchEvent e = new BenchEvent(); e.Run = run; e.Name = c.Request.QueryString["name"]; e.Body = body; e.Time = now; lock (events) events.Add(e);
      } else if (p == "/cmd") { string v; lock (cmds) { if (!cmds.TryGetValue(run, out v)) v = "wait"; } b = Encoding.UTF8.GetBytes(v); }
      else if (cache.ContainsKey(p)) { b = cache[p]; type = p.EndsWith(".html") ? "text/html; charset=utf-8" : p.EndsWith(".js") ? "text/javascript; charset=utf-8" : p.EndsWith(".css") ? "text/css" : p.EndsWith(".jpg") ? "image/jpeg" : "application/octet-stream"; }
      else c.Response.StatusCode = 404;
      c.Response.ContentType = type; c.Response.Headers["Cache-Control"] = "no-store"; c.Response.ContentLength64 = b.Length; c.Response.OutputStream.Write(b, 0, b.Length);
    } catch { } finally { try { c.Response.Close(); } catch { } }
  }
  public void SetCmd(string run, string cmd) { lock (cmds) cmds[run] = cmd; }
  public BenchEvent Find(string run, string name) { lock (events) { foreach (BenchEvent e in events) if (e.Run == run && e.Name == name) return e; } return null; }
  public BenchEvent WaitFor(string run, string name, int ms) { double end = Now() + ms; while (true) { BenchEvent e = Find(run, name); if (e != null || Now() > end) return e; Thread.Sleep(15); } }
  public void Stop() { l.Close(); }
}
