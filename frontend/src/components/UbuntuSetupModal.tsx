import React, { useState } from "react";
import { ArrowLeft, CheckCircle2, Cpu, Loader2, RefreshCw, Server, Terminal, Video, X } from "lucide-react";
import { localApi, type LocalUbuntuSetupState } from "../api";

interface Props {
  setup: LocalUbuntuSetupState;
  inline?: boolean;
  onComplete: (serverAddr: string) => void;
  onClose?: () => void;
}

export const UbuntuSetupWizard: React.FC<Props> = ({ setup, inline, onComplete, onClose }) => {
  const [view, setView] = useState<"ask" | "existing" | "ssh">("ask");
  const [existingAddr, setExistingAddr] = useState("");
  const [host, setHost] = useState("");
  const [port, setPort] = useState("22");
  const [user, setUser] = useState("ubuntu");
  const [pass, setPass] = useState("");
  const [serverPort, setServerPort] = useState("8090");
  const [selVideo, setSelVideo] = useState("");
  const [selAudio, setSelAudio] = useState("");

  const effectiveVideo = selVideo || setup.selected_video || setup.video_devices[0]?.path || "/dev/video0";
  const effectiveAudio = selAudio || setup.selected_audio || setup.audio_devices[0]?.id || "";

  const effectiveStep =
    setup.step === "done"
      ? "done"
      : setup.step === "installing"
      ? "installing"
      : setup.step === "pick"
      ? "pick"
      : view;

  const content = (
    <div className="space-y-4 text-xs">
      {effectiveStep === "ask" && (
        <div className="space-y-4">
          <div>
            <h3 className="text-base font-semibold text-white">Connect or Set Up Your Ubuntu Server</h3>
            <p className="text-slate-400 mt-1">
              FrameLink runs its capture, recording, and RTMP broadcast engine on a headless Ubuntu PC while you control everything from Windows with ultra-low RAM usage.
            </p>
          </div>
          <div className="grid grid-cols-1 gap-2.5 pt-1">
            <button
              onClick={() => setView("existing")}
              className="p-4 rounded-xl studio-card hover:border-sky-400/50 text-left transition flex items-center gap-3.5"
            >
              <div className="w-10 h-10 rounded-lg bg-white/[0.06] flex items-center justify-center text-slate-200 shrink-0">
                <Server className="w-5 h-5" />
              </div>
              <div>
                <div className="font-semibold text-sm text-white">Yes, FrameLink Server is already running</div>
                <div className="text-slate-400 text-[11px] mt-0.5">Enter your Ubuntu PC IP address and connect right away.</div>
              </div>
            </button>
            <button
              onClick={() => setView("ssh")}
              className="p-4 rounded-xl bg-sky-500/10 border border-sky-400/40 hover:bg-sky-500/15 text-left transition flex items-center gap-3.5"
            >
              <div className="w-10 h-10 rounded-lg bg-sky-500/20 flex items-center justify-center text-sky-300 shrink-0">
                <Terminal className="w-5 h-5" />
              </div>
              <div>
                <div className="font-semibold text-sm text-sky-200">No — Auto-Setup My Ubuntu PC over SSH</div>
                <div className="text-slate-300 text-[11px] mt-0.5">
                  Connect via SSH, detect your plugged-in capture card, install dependencies &amp; systemd auto-start, and detect IP automatically.
                </div>
              </div>
            </button>
          </div>
        </div>
      )}

      {effectiveStep === "existing" && (
        <div className="space-y-4">
          <h3 className="text-base font-semibold text-white">Connect to Existing Server</h3>
          <div>
            <label className="block text-slate-400 mb-1.5">Ubuntu Server IP &amp; Port</label>
            <div className="flex gap-2">
              <input
                value={existingAddr}
                onChange={(e) => setExistingAddr(e.target.value)}
                placeholder="e.g. 192.168.1.50:8090"
                className="flex-1 studio-input px-3 py-2 font-mono text-xs"
              />
              <button
                disabled={setup.busy || !existingAddr.trim()}
                onClick={() => localApi.ubuntuTest(existingAddr.trim())}
                className="px-4 py-2 rounded-lg bg-sky-500 hover:bg-sky-400 text-slate-950 font-semibold disabled:opacity-40"
              >
                Test &amp; Connect
              </button>
            </div>
          </div>
          <button
            onClick={() => { localApi.ubuntuReset(); setView("ask"); }}
            className="flex items-center gap-1 text-slate-400 hover:text-white"
          >
            <ArrowLeft className="w-3.5 h-3.5" /> Back
          </button>
        </div>
      )}

      {effectiveStep === "ssh" && (
        <div className="space-y-3.5">
          <div>
            <h3 className="text-base font-semibold text-white">Step 1: SSH Into Your Ubuntu PC</h3>
            <p className="text-slate-400 mt-0.5">
              Connect your HDMI/USB capture card to your Ubuntu PC, then enter SSH login details below.
            </p>
          </div>
          <div className="grid grid-cols-3 gap-2.5">
            <div className="col-span-2">
              <label className="block text-slate-400 mb-1">Ubuntu IP / Hostname</label>
              <input
                value={host}
                onChange={(e) => setHost(e.target.value)}
                placeholder="192.168.1.50"
                className="w-full studio-input px-3 py-2 font-mono"
              />
            </div>
            <div>
              <label className="block text-slate-400 mb-1">SSH Port</label>
              <input value={port} onChange={(e) => setPort(e.target.value)} className="w-full studio-input px-3 py-2 font-mono" />
            </div>
            <div>
              <label className="block text-slate-400 mb-1">Username</label>
              <input value={user} onChange={(e) => setUser(e.target.value)} className="w-full studio-input px-3 py-2" />
            </div>
            <div>
              <label className="block text-slate-400 mb-1">Password</label>
              <input
                type="password"
                value={pass}
                onChange={(e) => setPass(e.target.value)}
                className="w-full studio-input px-3 py-2"
              />
            </div>
            <div>
              <label className="block text-slate-400 mb-1">Server Port</label>
              <input value={serverPort} onChange={(e) => setServerPort(e.target.value)} className="w-full studio-input px-3 py-2 font-mono" />
            </div>
          </div>
          <div className="flex items-center justify-between pt-2">
            <button onClick={() => setView("ask")} className="flex items-center gap-1 text-slate-400 hover:text-white">
              <ArrowLeft className="w-3.5 h-3.5" /> Back
            </button>
            <button
              disabled={setup.busy || !host.trim() || !user.trim()}
              onClick={() => localApi.ubuntuScan({ host, port, user, pass, server_port: serverPort })}
              className="px-4 py-2 rounded-lg bg-sky-500 hover:bg-sky-400 text-slate-950 font-semibold disabled:opacity-40"
            >
              Connect &amp; Scan Capture Cards →
            </button>
          </div>
        </div>
      )}

      {effectiveStep === "pick" && (
        <div className="space-y-3.5">
          <div className="flex items-center justify-between">
            <div>
              <h3 className="text-base font-semibold text-white">Step 2: Select Your Capture Card</h3>
              <p className="text-slate-400 mt-0.5">
                Detected Ubuntu IP: <span className="font-mono text-sky-300">{setup.detected_lan_ip}</span>
              </p>
            </div>
            <button
              disabled={setup.busy}
              onClick={() => localApi.ubuntuScan({ host, port, user, pass, server_port: serverPort })}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-white/[0.06] border border-white/[0.1] hover:bg-white/[0.1]"
            >
              <RefreshCw className="w-3.5 h-3.5" /> Re-Scan Devices
            </button>
          </div>

          <div className="space-y-1.5">
            <div className="text-slate-300 font-semibold flex items-center gap-1.5">
              <Video className="w-3.5 h-3.5 text-sky-400" /> Available Video Capture Devices
            </div>
            {setup.video_devices.length === 0 ? (
              <div className="p-3 rounded-lg bg-amber-500/10 border border-amber-400/30 text-amber-200">
                No capture card detected yet. Plug in your HDMI/USB capture card and click <b>Re-Scan Devices</b>.
              </div>
            ) : (
              <div className="space-y-1">
                {setup.video_devices.map((d) => (
                  <button
                    key={d.path}
                    onClick={() => setSelVideo(d.path)}
                    className={`w-full text-left px-3 py-2 rounded-lg border transition ${
                      effectiveVideo === d.path
                        ? "bg-sky-500/20 border-sky-400 text-white"
                        : "bg-white/[0.03] border-white/[0.07] text-slate-300 hover:border-white/20"
                    }`}
                  >
                    <span className="font-mono text-sky-300 mr-2">{d.path}</span>
                    <span>{d.name}</span>
                  </button>
                ))}
              </div>
            )}
          </div>

          <div className="space-y-1.5">
            <div className="text-slate-300 font-semibold flex items-center gap-1.5">
              <Cpu className="w-3.5 h-3.5 text-emerald-400" /> Available Audio Capture Devices (ALSA)
            </div>
            <div className="space-y-1 max-h-28 overflow-y-auto">
              {setup.audio_devices.map((a) => (
                <button
                  key={a.id}
                  onClick={() => setSelAudio(a.id)}
                  className={`w-full text-left px-3 py-1.5 rounded-lg border transition ${
                    effectiveAudio === a.id
                      ? "bg-emerald-500/20 border-emerald-400 text-white"
                      : "bg-white/[0.03] border-white/[0.07] text-slate-300 hover:border-white/20"
                  }`}
                >
                  <span className="font-mono text-emerald-300 mr-2">{a.id}</span>
                  <span>{a.label}</span>
                </button>
              ))}
            </div>
          </div>

          <div className="flex items-center justify-between pt-2">
            <button
              onClick={() => { localApi.ubuntuReset(); setView("ssh"); }}
              className="flex items-center gap-1 text-slate-400 hover:text-white"
            >
              <ArrowLeft className="w-3.5 h-3.5" /> Back
            </button>
            <button
              disabled={setup.busy}
              onClick={() =>
                localApi.ubuntuInstall({
                  host,
                  port,
                  user,
                  pass,
                  server_port: serverPort,
                  video: effectiveVideo,
                  audio: effectiveAudio,
                })
              }
              className="px-4 py-2 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-slate-950 font-semibold disabled:opacity-40"
            >
              Install &amp; Start FrameLink Server →
            </button>
          </div>
        </div>
      )}

      {effectiveStep === "installing" && (
        <div className="space-y-3">
          <div className="flex items-center gap-2 text-sky-300 font-semibold">
            <Loader2 className="w-4 h-4 animate-spin" />
            <span>{setup.status_line || "Installing FrameLink Server on Ubuntu..."}</span>
          </div>
          <div className="p-3 rounded-xl bg-black/60 border border-white/[0.08] font-mono text-[11px] text-slate-300 h-52 overflow-y-auto space-y-0.5">
            {setup.logs.map((l, i) => (
              <div key={i}>{l}</div>
            ))}
          </div>
          {setup.error && !setup.busy && (
            <button
              onClick={() => localApi.ubuntuReset()}
              className="px-3 py-1.5 rounded-lg bg-white/[0.08] text-slate-200"
            >
              ← Retry Setup
            </button>
          )}
        </div>
      )}

      {effectiveStep === "done" && setup.final_server_addr && (
        <div className="p-4 rounded-xl bg-emerald-500/10 border border-emerald-400/40 space-y-3">
          <div className="flex items-center gap-2 text-emerald-300 text-sm font-semibold">
            <CheckCircle2 className="w-5 h-5" />
            <span>FrameLink Server Ready!</span>
          </div>
          <div className="text-slate-200">
            Detected Server Address: <span className="font-mono text-sky-300">{setup.final_server_addr}</span>
          </div>
          <button
            onClick={() => {
              const addr = setup.final_server_addr!;
              localApi.ubuntuReset();
              onComplete(addr);
            }}
            className="px-5 py-2 rounded-lg bg-emerald-500 hover:bg-emerald-400 text-slate-950 font-semibold"
          >
            Connect &amp; Continue →
          </button>
        </div>
      )}

      {setup.busy && effectiveStep !== "installing" && (
        <div className="flex items-center gap-2 text-sky-300">
          <Loader2 className="w-3.5 h-3.5 animate-spin" />
          <span>{setup.status_line}</span>
        </div>
      )}
      {setup.error && (
        <div className="p-2.5 rounded-lg bg-rose-500/15 border border-rose-400/40 text-rose-200">{setup.error}</div>
      )}
    </div>
  );

  if (inline) return content;

  return (
    <div className="fixed inset-0 z-50 bg-black/75 backdrop-blur-sm flex items-center justify-center p-4">
      <div className="w-full max-w-xl studio-panel border rounded-2xl shadow-2xl overflow-hidden">
        <div className="h-12 px-5 border-b border-white/[0.07] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Server className="w-4 h-4 text-sky-400" />
            <h2 className="text-sm font-semibold">FrameLink — Ubuntu Server Setup</h2>
          </div>
          {onClose && (
            <button onClick={onClose} className="p-1.5 rounded-lg hover:bg-white/[0.08] text-slate-400">
              <X className="w-4 h-4" />
            </button>
          )}
        </div>
        <div className="p-5">{content}</div>
      </div>
    </div>
  );
};
