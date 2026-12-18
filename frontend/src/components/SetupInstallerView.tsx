import React, { useEffect, useState } from "react";
import { CheckCircle2, FolderOpen, Rocket } from "lucide-react";
import { localApi, type LocalState } from "../api";
import { UbuntuSetupWizard } from "./UbuntuSetupModal";

export const SetupInstallerView: React.FC = () => {
  const [phase, setPhase] = useState<"options" | "ubuntu" | "done">("options");
  const [installDir, setInstallDir] = useState("");
  const [version, setVersion] = useState("1.6.0");
  const [desktopShortcut, setDesktopShortcut] = useState(true);
  const [startMenuShortcut, setStartMenuShortcut] = useState(true);
  const [registerUninstall, setRegisterUninstall] = useState(true);
  const [busy, setBusy] = useState(false);
  const [err, setErr] = useState<string | null>(null);
  const [installedPath, setInstalledPath] = useState("");
  const [configuredServer, setConfiguredServer] = useState<string | null>(null);
  const [local, setLocal] = useState<LocalState | null>(null);

  useEffect(() => {
    const blockMenu = (e: MouseEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) return;
      e.preventDefault();
    };
    window.addEventListener("contextmenu", blockMenu);
    localApi.setupInfo().then((info) => {
      setInstallDir(info.default_dir);
      setVersion(info.version);
    }).catch(() => {});
    const id = window.setInterval(() => {
      localApi.getState().then(setLocal).catch(() => {});
    }, 450);
    return () => {
      window.removeEventListener("contextmenu", blockMenu);
      window.clearInterval(id);
    };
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
    <div className="h-screen w-screen flex flex-col bg-[#1b1d22] text-[#e2e5eb]">
      {/* Native Installer Header */}
      <header className="px-5 py-3.5 bg-[#252932] border-b border-[#14161a] flex items-center justify-between">
        <div className="flex items-center gap-3">
          <img src="/assets/app.png" alt="FrameLink" draggable={false} className="w-8 h-8 rounded-[4px]" />
          <div>
            <div className="text-[15px] font-semibold tracking-tight text-white">FrameLink Setup</div>
            <div className="text-[11px] text-[#9aa1ae]">Version {version} · Windows x64 Installer</div>
          </div>
        </div>
        <div className="flex items-center gap-1.5 text-[11px]">
          {(["options", "ubuntu", "done"] as const).map((p, idx) => (
            <span
              key={p}
              className={`px-2 py-0.5 rounded-[3px] border ${
                phase === p
                  ? "bg-[#2563eb] border-[#3b82f6] text-white font-semibold"
                  : "bg-[#1b1e24] border-[#323742] text-[#8d96a6]"
              }`}
            >
              {idx + 1}. {p === "options" ? "Install" : p === "ubuntu" ? "Ubuntu Server" : "Finish"}
            </span>
          ))}
        </div>
      </header>

      <main className="flex-1 overflow-y-auto p-6">
        {phase === "options" && (
          <div className="max-w-xl mx-auto space-y-4 text-xs">
            <div>
              <h2 className="text-base font-semibold text-white">Install FrameLink on Windows</h2>
              <p className="text-[#9aa1ae] mt-1">
                Lightweight dual-PC streaming &amp; capture studio with transparent click-through game chat HUD, WASAPI audio Y-splitter, and GitHub auto-updates.
              </p>
            </div>

            <div className="space-y-1.5">
              <label className="block text-[#cbd2de] font-medium">Installation Folder</label>
              <div className="flex gap-2">
                <input
                  value={installDir}
                  onChange={(e) => setInstallDir(e.target.value)}
                  className="flex-1 studio-input px-2.5 py-1.5 font-mono text-xs"
                />
                <button
                  onClick={() => localApi.setupPickFolder().then((r) => r.dir && setInstallDir(r.dir))}
                  className="flex items-center gap-1.5 px-3 py-1.5 app-btn"
                >
                  <FolderOpen className="w-3.5 h-3.5" /> Browse...
                </button>
              </div>
            </div>

            <div className="p-3.5 rounded-[3px] studio-card space-y-2">
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input type="checkbox" checked={desktopShortcut} onChange={(e) => setDesktopShortcut(e.target.checked)} className="w-3.5 h-3.5 accent-[#3b82f6]" />
                <span>Create Desktop Shortcut</span>
              </label>
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input type="checkbox" checked={startMenuShortcut} onChange={(e) => setStartMenuShortcut(e.target.checked)} className="w-3.5 h-3.5 accent-[#3b82f6]" />
                <span>Create Start Menu Shortcut</span>
              </label>
              <label className="flex items-center gap-2.5 cursor-pointer">
                <input type="checkbox" checked={registerUninstall} onChange={(e) => setRegisterUninstall(e.target.checked)} className="w-3.5 h-3.5 accent-[#3b82f6]" />
                <span>Register in Windows Apps &amp; Features (Uninstall support)</span>
              </label>
            </div>

            {err && <div className="p-2.5 rounded-[3px] bg-[#7f1d1d]/40 border border-[#dc2626] text-rose-200">{err}</div>}

            <div className="pt-2">
              <button
                disabled={busy}
                onClick={doInstall}
                className="px-5 py-2 app-btn-primary font-semibold text-xs"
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
            <div className="pt-3 border-t border-[#303540] flex justify-end">
              <button onClick={() => setPhase("done")} className="text-xs text-[#9aa1ae] hover:text-white">
                Skip Ubuntu setup for now →
              </button>
            </div>
          </div>
        )}

        {phase === "done" && (
          <div className="max-w-xl mx-auto p-5 rounded-[4px] studio-card space-y-4 text-xs">
            <div className="flex items-center gap-2.5 text-emerald-400 text-base font-semibold">
              <CheckCircle2 className="w-5 h-5" />
              <span>FrameLink Installed Successfully</span>
            </div>
            <div className="space-y-1 text-[#cbd2de]">
              <div>Installed to: <span className="font-mono text-[#93c5fd]">{installedPath}</span></div>
              {configuredServer && (
                <div>Ubuntu Server Ready: <span className="font-mono text-emerald-300">{configuredServer}</span></div>
              )}
            </div>
            <div className="flex gap-2.5 pt-2">
              <button
                onClick={() => localApi.setupLaunch()}
                className="flex items-center gap-2 px-4 py-2 app-btn-primary font-semibold"
              >
                <Rocket className="w-3.5 h-3.5" /> Launch FrameLink
              </button>
              <button onClick={() => localApi.setupClose()} className="px-4 py-2 app-btn">
                Close
              </button>
            </div>
          </div>
        )}
      </main>
    </div>
  );
};
