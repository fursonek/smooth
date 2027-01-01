# Optional local AI settings search

Smooth's ordinary search works without a model, and is unchanged by default.
This opt-in experiment helps find a Windows Settings page from a natural-language
question. Enable **Local AI search** under **Start and search**. In Start, click
the **AI** button beside the search box (or type `ai:` / `ии:`), write a question,
then press Enter. The suggestion opens only if you choose it. Click AI again to
return to ordinary search.

This is not a general chatbot or a desktop agent. The model receives only the
explicit question and a static catalogue of 27 Windows settings pages. It
returns a constrained numeric label, which Smooth validates and resolves
against its existing table. No model-supplied commands, URLs or file paths
are executed. Nothing is sent to a cloud API. Smooth adds no new dependency,
polling, implicit download, model installation or background inference. The
backend is separate and consumes memory while you have it running.

## Try it on Windows

Use a separate copy of [llama.cpp v1.3.0](https://github.com/ggml-org/llama.cpp/releases/tag/v1.3.0)
(b13865) and [LiquidAI LFM3-1.7B-GGUF](https://huggingface.co/LiquidAI/LFM3-1.7B-GGUF),
`LFM3-1.7B-Q4_K_M.gguf` (~1.1 GB, separate model licence). No weights are
distributed with Smooth. Other compatible model servers may work but have not
been tested. Start the server on IPv4 loopback, with a temporary API key, and
pass the same key to Smooth. Do not bind it to a public interface.

From the Smooth checkout in PowerShell, adjust the two paths first:

```powershell
$llama = 'C:\path\to\llama-server.exe'
$model = 'C:\path\to\LFM3-1.7B-Q4_K_M.gguf'
cargo build -p smooth-shell --profile fast
if ($LASTEXITCODE -ne 0) { throw 'Smooth build failed' }
$env:SMOOTH_AI_KEY = [guid]::NewGuid().ToString('N') + [guid]::NewGuid().ToString('N')
$keyFile = Join-Path $env:TEMP ("smooth-local-" + [guid]::NewGuid().ToString('N') + ".key")
[IO.File]::WriteAllText($keyFile, $env:SMOOTH_AI_KEY)
$server = $null
try {
    $server = Start-Process $llama -ArgumentList "-m `"$model`" --host 127.0.0.1 --port 17862 --alias smooth-local -c 2048 -ngl 0 --parallel 1 --no-ui --reasoning-budget 128 --api-key-file `"$keyFile`"" -PassThru
    Start-Process .\target\fast\smooth.exe -ArgumentList '--try' -Wait
} finally {
    if ($server -and !$server.HasExited) { Stop-Process -Id $server.Id }
    Remove-Item $keyFile -ErrorAction SilentlyContinue
    Remove-Item Env:SMOOTH_AI_KEY -ErrorAction SilentlyContinue
}
```

The shell uses a direct, bounded request to `127.0.0.1:17862`, no proxy,
redirects, DNS or fallback URL. The external model process is deliberately
manual in this first iteration. Closing Start or editing the question
invalidates a pending answer; no new model request starts while the earlier
one is still in flight. Responses are limited to 32 KiB and a bounded read
deadline. Smooth does not save these queries in search habits; how a
separately operated backend logs requests is up to that backend.

## Verification

Run the repository's normal fmt, clippy and tests. An optional portable
end-to-end evaluation goes through the actual request builder, parser and
loopback transport. While the authenticated server is running:

```powershell
cargo run -p smooth-core --example local_ai_eval --locked
```

This checks 30 settings requests and 10 unrelated requests (English,
Russian and German). It is a small synthetic routing benchmark, not a
general model benchmark. [Individual results](local-ai-eval.tsv), using LFM3-1.7B Q4_K_M
with llama.cpp b13865, CPU only, six threads, 2K context and reasoning budget
128: 28/30 settings correctly routed, 7/10 unrelated queries rejected,
35/40 overall, zero malformed or timed-out replies. Median end-to-end
model request latency was 4.31 seconds (cloud Linux CPU; this is not a
Windows performance measurement). Two settings were confused with nearby
pages; three unrelated requests suggested an existing settings page.
The model can still suggest a wrong page; suggestions never run automatically.

On Windows, use `--try` and check app/file/calculator search both before and
after enabling AI, switching the mode with the button, choosing the suggested
page, closing/reopening or editing while inference runs, backend failures,
taskbar restoration and idle CPU/RAM. Inspect images rendered from the
actual native views, for example:

```powershell
target\fast\smooth.exe --render search-ai ask.png
target\fast\smooth.exe --render search-ai-answer answer-dark.png
target\fast\smooth.exe --render search-ai-answer answer-light.png light
target\fast\smooth.exe --render search-ai-answer answer-ru.png ru
target\fast\smooth.exe --render search-ai-busy busy-de.png de
target\fast\smooth.exe --render settings-search opt-in.png
```

Windows UI rendering and real idle overhead still need to be verified on a
Windows machine. No claim is made that the change is ready to merge until
those checks are done.
