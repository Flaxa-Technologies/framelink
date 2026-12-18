import React, { useEffect, useState } from "react";
import { CheckCircle2, FolderOpen, Rocket } from "lucide-react";
import { localApi, type LocalState } from "../api";
import { UbuntuSetupWizard } from "./UbuntuSetupModal";

export const SetupInstallerView: React.FC = () => {
  const [phase, setPhase] = useState<"options" | "ubuntu" | "done">("options");
  const [installDir, setInstallDir] = useState("");
  const [version, setVersion] = useState("1.1.0");
  const [desktopShortcut, setDesktopShortcut] = useState(true);
  const [startMenuShortcut, setStartMenuShortcut] = useState(true);
  const [registerUninstall, setRegisterUninstall] = useState(true);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [installedPath, setInstalledPath] = useState("");
  const [configuredServer, setConfiguredServer] = useState<string | null>(null);
  const [local, setLocal] = useState<LocalState | null>(null);

  useEffect(() => {
    localApi.setupInfo().then((info) => {
      setInstallDir(info.default_dir);
      setVersion(info.version);
    }).catch(() => {});
    const id = window.setInterval(() => {
      localApi.getState().then(setLocal).catch(() => {});
    }, 450);
    return () => window.clearInterval(id);
  }, []);

  const doInstall = async () => {
    setBusy(true);
    setErr(null);
    try {
      const res = await localApi.setupInstall({
        install_dir: installDir,
        desktop_shortcut: desktopShortcut,
        start_menu_shortcut: startMenuShortcut,
        register_uninstall: registerUninstall,
      });
      setInstalledPath(res.exe_path);
      setPhase("ubuntu");
    } catch (e) {
      setErr((e as Error).message);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="h-screen w-screen flex flex-col bg-[#07090e] text-slate-100">
      {/* Installer Header */}
      <header className="px-6 py-4 bg-[#0c1018] border-b border-white/[0.07] flex items-center justify-between">
        <div className="flex items-center gap-3">
          <div className="w-9 h-9 rounded-xl bg-sky-500/15 border border-sky-400/50 flex items-center justify-center font-black text-sky-400 text-sm">
            FL
          </div>
          <div>
            <div className="text-base font-bold tracking-tight text-white">FrameLink Setup</div>
            <div className="text-[11px] text-slate-400">Version {version} · Windows Installer</div>
          </div>
        </div>
        <div className="flex items-center gap-1.5 text-[11px]">
          {(["options", "ubuntu", "done"] as const).map((p, idx) => (
            <span
              key={p}
              className={`px-2.5 py-1 rounded-full ${
                phase === p ? "bg-sky-500/20 text-sky-300 font-semibold" : "text-slate-500"
              }`}
            >
              {idx + 1}. {p === "options" ? "Install" : p === "ubuntu" ? "Ubuntu Server" : "Launch"}
            </span>
          ))}
        </div>
      </header>

      <main className="flex-1 overflow-y-auto p-6">
        {phase === "options" && (
          <div className="max-w-xl mx-auto space-y-5 text-xs">
            <div>
              <h2 className="text-lg font-semibold text-white">Install FrameLink on Windows</h2>
              <p className="text-slate-400 mt-1">
                Lightweight dual-PC streaming &amp; capture studio with click-through game chat HUD, WASAPI audio Y-splitter, and automatic GitHub updates.
              </p>
            </div>

            <div className="space-y-1.5">
              <label className="block text-slate-300 font-medium">Installation Folder</label>
              <div className="flex gap-2">
                <input
                  value={installDir}
                  onChange={(e) => setInstallDir(e.target.value)}
                  className="flex-1 studio-input px-3 py-2 font-mono text-xs"
                />
                <button
                  onClick={() => localApi.setupPickFolder().then((r) => r.dir && setInstallDir(r.dir))}
                  className="flex items-center gap-1.5 px-3 py-2 rounded-lg bg-white/[0.06] hover:bg-white/[0.1] border border-white/[0.1]"
                >
                  <FolderOpen className="w-3.5 h-3.5" /> Browse
                </button>
              </div>
            </div>

            <div className="p-4 rounded-xl studio-card space-y-2.5">
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input type="checkbox" checked={desktopShortcut} onChange={(e) => setDesktopShortcut(e.target.checked)} className="w-4 h-4 accent-sky-400" />
                <span className="text-slate-200">Create Desktop Shortcut</span>
              </label>
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input type="checkbox" checked={startMenuShortcut} onChange={(e) => setStartMenuShortcut(e.target.checked)} className="w-4 h-4 accent-sky-400" />
                <span className="text-slate-200">Create Start Menu Shortcut</span>
              </label>
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input type="checkbox" checked={registerUninstall} onChange={(e) => setRegisterUninstall(e.target.checked)} className="w-4 h-4 accent-sky-400" />
                <span className="text-slate-200">Register in Windows Apps &amp; Features (Uninstall support)</span>
              </label>
            </div>

            {err && <div className="p-3 rounded-lg bg-rose-500/15 border border-rose-400/40 text-rose-200">{err}</div>}

            <div className="pt-2">
              <button
                disabled={busy}
                onClick={doInstall}
                className="px-6 py-2.5 rounded-xl bg-sky-500 hover:bg-sky-400 text-slate-950 font-bold text-sm disabled:opacity-50"
              >
                {busy ? "Installing..." : "Install FrameLink →"}
              </button>
            </div>
          </div>
        )}

        {phase === "ubuntu" && local && (
          <div className="max-w-xl mx-auto space-y-4">
            <UbuntuSetupWizard
              inline
              setup={local.ubuntu_setup}
              onComplete={async (addr) => {
                await localApi.setupSaveServer(addr);
                setConfiguredServer(addr);
                setPhase("done");
              }}
            />
            <div className="pt-3 border-t border-white/[0.07] flex justify-end">
              <button
                onClick={() => setPhase("done")}
                className="text-xs text-slate-400 hover:text-slate-200"
              >
                Skip Ubuntu setup for now →
              </button>
            </div>
          </div>
        )}

        {phase === "done" && (
          <div className="max-w-xl mx-auto p-6 rounded-2xl studio-card space-y-4 text-xs">
            <div className="flex items-center gap-2.5 text-emerald-400 text-lg font-bold">
              <CheckCircle2 className="w-6 h-6" />
              <span>FrameLink Installed Successfully!</span>
            </div>
            <div className="space-y-1 text-slate-300">
              <div>Installed to: <span className="font-mono text-sky-300">{installedPath}</span></div>
              {configuredServer && (
                <div>Ubuntu Server Ready: <span className="font-mono text-emerald-300">{configuredServer}</span></div>
              )}
            </div>
            <div className="flex gap-3 pt-2">
              <button
                onClick={() => localApi.setupLaunch()}
                className="flex items-center gap-2 px-5 py-2.5 rounded-xl bg-emerald-500 hover:bg-emerald-400 text-slate-950 font-bold text-sm"
              >
                <Rocket className="w-4 h-4" /> Launch FrameLink Now
              </button>
              <button
                onClick={() => localApi.setupClose()}
                className="px-4 py-2.5 rounded-xl bg-white/[0.06] hover:bg-white/[0.1] text-slate-200"
              >
                Close
              </button>
            </div>
          </div>
        )}
      </main>
    </div>
  );
};
