// Maps DOM KeyboardEvent (preferring physical e.code so Shift+1, Numpad0..9, punctuation all work)
// into FrameLink's Win32 Virtual-Key serialized combo string (e.g. "C+S+49", "97", "116").

const CODE_TO_VK: Record<string, number> = {
  Backspace: 0x08,
  Tab: 0x09,
  Enter: 0x0d,
  NumpadEnter: 0x0d,
  Pause: 0x13,
  Space: 0x20,
  PageUp: 0x21,
  PageDown: 0x22,
  End: 0x23,
  Home: 0x24,
  ArrowLeft: 0x25,
  ArrowUp: 0x26,
  ArrowRight: 0x27,
  ArrowDown: 0x28,
  Insert: 0x2d,
  Delete: 0x2e,
  Numpad0: 0x60,
  Numpad1: 0x61,
  Numpad2: 0x62,
  Numpad3: 0x63,
  Numpad4: 0x64,
  Numpad5: 0x65,
  Numpad6: 0x66,
  Numpad7: 0x67,
  Numpad8: 0x68,
  Numpad9: 0x69,
  NumpadMultiply: 0x6a,
  NumpadAdd: 0x6b,
  NumpadSubtract: 0x6d,
  NumpadDecimal: 0x6e,
  NumpadDivide: 0x6f,
  ScrollLock: 0x91,
  Semicolon: 0xba,
  Equal: 0xbb,
  Comma: 0xbc,
  Minus: 0xbd,
  Period: 0xbe,
  Slash: 0xbf,
  Backquote: 0xc0,
  BracketLeft: 0xdb,
  Backslash: 0xdc,
  BracketRight: 0xdd,
  Quote: 0xde,
};

export function keyEventToRaw(e: KeyboardEvent): string | null {
  if (["Control", "Alt", "Shift", "Meta"].includes(e.key)) return null;
  let vk: number | null = null;
  const code = e.code || "";

  if (code in CODE_TO_VK) {
    vk = CODE_TO_VK[code];
  } else if (/^Key([A-Z])$/.test(code)) {
    vk = code.charCodeAt(3);
  } else if (/^Digit([0-9])$/.test(code)) {
    vk = code.charCodeAt(5);
  } else if (/^F([1-9]|1[0-9]|2[0-4])$/.test(code)) {
    vk = 0x70 + (parseInt(code.slice(1), 10) - 1);
  } else {
    const k = e.key;
    if (/^F([1-9]|1[0-9]|2[0-4])$/i.test(k)) {
      vk = 0x70 + (parseInt(k.slice(1), 10) - 1);
    } else if (k.length === 1 && /[a-zA-Z0-9]/.test(k)) {
      vk = k.toUpperCase().charCodeAt(0);
    }
  }

  if (vk === null) return null;
  return `${e.ctrlKey ? "C+" : ""}${e.altKey ? "A+" : ""}${e.shiftKey ? "S+" : ""}${vk}`;
}
