// The HTTP side: a listener thread that turns each request into a Request, queues it for the game thread, and writes
// the answer the game thread gives back. Only 127.0.0.1 is listened on.

using System;
using System.Collections.Concurrent;
using System.Collections.Generic;
using System.IO;
using System.Net;
using System.Text;
using System.Threading;
using Newtonsoft.Json;
using Newtonsoft.Json.Linq;
using StardewModdingAPI;

namespace SdvBotBridge
{
    internal class Request
    {
        public string Method;
        public string Path;
        public Dictionary<string, string> QueryValues = new Dictionary<string, string>();
        public JObject Body = new JObject();
        /// <summary>What an action did, set when it was applied.</summary>
        public JObject Result;
        /// <summary>"Answer once this much game time has gone by" (the bot's wait, in ModEntry.Pulse units; 0: at once).</summary>
        public long After;
        /// <summary>The pulse at which a waiting request is answered, and what the game looked like when it began to wait.</summary>
        public long Due;
        public int Mark;
        private JObject answer;
        private readonly ManualResetEventSlim done = new ManualResetEventSlim(false);

        public string Query(string key) => QueryValues.TryGetValue(key, out var v) ? v : "";

        public void Reply(JObject a)
        {
            answer = a;
            done.Set();
        }

        public JObject Wait(int ms) => done.Wait(ms) ? answer : null;
    }

    internal class Server
    {
        private readonly HttpListener listener = new HttpListener();
        private readonly ConcurrentQueue<Request> queue;
        /// <summary>Set whenever a request has been queued: the game thread waits on it for the bot's next word.</summary>
        private readonly AutoResetEvent arrived;
        private readonly IMonitor monitor;
        private Thread thread;
        private volatile bool running;

        public Server(string host, int port, ConcurrentQueue<Request> queue, AutoResetEvent arrived, IMonitor monitor)
        {
            listener.Prefixes.Add($"http://{host}:{port}/");
            this.queue = queue;
            this.arrived = arrived;
            this.monitor = monitor;
        }

        public void Start()
        {
            try
            {
                listener.Start();
            }
            catch (Exception ex)
            {
                monitor.Log($"could not listen for the bot: {ex.Message}", LogLevel.Error);
                return;
            }
            running = true;
            thread = new Thread(Loop) { IsBackground = true, Name = "SdvBotBridge" };
            thread.Start();
            monitor.Log($"listening for the bot on {string.Join(", ", listener.Prefixes)}", LogLevel.Info);
        }

        public void Stop()
        {
            running = false;
            try
            {
                listener.Stop();
            }
            catch (Exception)
            {
            }
        }

        private void Loop()
        {
            while (running)
            {
                HttpListenerContext ctx;
                try
                {
                    ctx = listener.GetContext();
                }
                catch (Exception)
                {
                    if (!running)
                        return;
                    continue;
                }
                // each connection on its own thread: a slow answer must not hold up the next request
                ThreadPool.QueueUserWorkItem(_ => Handle(ctx));
            }
        }

        private void Handle(HttpListenerContext ctx)
        {
            JObject answer;
            int code = 200;
            try
            {
                var req = new Request { Method = ctx.Request.HttpMethod, Path = ctx.Request.Url.AbsolutePath };
                foreach (string key in ctx.Request.QueryString.AllKeys)
                {
                    if (key != null)
                        req.QueryValues[key] = ctx.Request.QueryString[key];
                }
                if (req.Method == "POST")
                {
                    using var reader = new StreamReader(ctx.Request.InputStream, Encoding.UTF8);
                    string text = reader.ReadToEnd();
                    req.Body = string.IsNullOrWhiteSpace(text) ? new JObject() : JObject.Parse(text);
                }
                if (long.TryParse(req.Query("after"), out long after) && after > 0)
                    req.After = Math.Min(after, 600);
                queue.Enqueue(req);
                arrived.Set();
                // a hung game never answers: the bot times out and its supervisor restarts the game
                answer = req.Wait(30000) ?? Util.Error("the game did not answer in time");
                if ((string)answer["status"] == "error")
                    code = 409;
            }
            catch (Exception ex)
            {
                answer = Util.Error(ex.Message);
                code = 400;
            }
            try
            {
                byte[] bytes = Encoding.UTF8.GetBytes(answer.ToString(Formatting.None));
                ctx.Response.StatusCode = code;
                ctx.Response.ContentType = "application/json";
                ctx.Response.ContentLength64 = bytes.Length;
                ctx.Response.OutputStream.Write(bytes, 0, bytes.Length);
                ctx.Response.OutputStream.Close();
            }
            catch (Exception)
            {
                // the bot hung up: nothing to do
            }
        }
    }
}
