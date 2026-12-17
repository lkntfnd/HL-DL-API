import './copy-fallback.css';

export const COPY_BLOCKED_NOTICE = 'Copy blocked. Press Cmd/Ctrl+C in the box.';

let region: HTMLElement | null = null;
let clearTimer: ReturnType<typeof setTimeout> | null = null;

export function announceCopy(message: string): void {
  if (!region?.isConnected) {
    region = document.createElement('div');
    region.className = 'visually-hidden';
    region.setAttribute('role', 'status');
    document.body.append(region);
  }
  region.textContent = '';
  const target = region;
  queueMicrotask(() => (target.textContent = message));
  if (clearTimer !== null) clearTimeout(clearTimer);
  clearTimer = setTimeout(() => (target.textContent = ''), 3_000);
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    showManualCopy(text);
    return false;
  }
}

let dismissCurrent: (() => void) | null = null;

function copyHint(): string {
  const mac = /Mac|iPhone|iPad/.test(navigator.platform ?? '');
  return mac ? 'Press Cmd+C to copy' : 'Press Ctrl+C to copy';
}

// Clipboard writes can be denied (permissions, insecure context). Select the text in a
// read-only field so the keyboard copy still works.
function showManualCopy(text: string) {
  dismissCurrent?.();
  const origin = document.activeElement instanceof HTMLElement ? document.activeElement : null;

  const box = document.createElement('div');
  box.className = 'copy-fallback';
  box.setAttribute('role', 'group');
  box.setAttribute('aria-label', 'Copy manually');

  const input = document.createElement('input');
  input.type = 'text';
  input.readOnly = true;
  input.value = text;
  input.spellcheck = false;
  input.setAttribute('aria-label', 'Text to copy');
  input.setAttribute('aria-describedby', 'copy-fallback-hint');

  const hint = document.createElement('span');
  hint.id = 'copy-fallback-hint';
  hint.textContent = `${copyHint()}, Esc to close`;

  box.append(input, hint);
  document.body.append(box);

  function dismiss() {
    if (dismissCurrent !== dismiss) return;
    dismissCurrent = null;
    input.removeEventListener('blur', dismiss);
    box.remove();
    if (origin?.isConnected) origin.focus();
  }
  dismissCurrent = dismiss;

  input.addEventListener('keydown', (e) => {
    if (e.key !== 'Escape') return;
    e.preventDefault();
    e.stopPropagation();
    dismiss();
  });
  input.addEventListener('copy', () => setTimeout(dismiss, 0));
  input.focus();
  input.select();
  input.addEventListener('blur', dismiss);
}
