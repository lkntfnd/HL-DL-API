export interface SseMessage {
  event: string;
  data: string;
  id: string | null;
}

export class SseParser {
  #decoder = new TextDecoder('utf-8');
  #pending = '';
  #skipLeadingLF = false;
  #event = '';
  #data: string[] = [];
  #lastEventId: string | null = null;
  retryMs: number | null = null;

  push(chunk: Uint8Array): SseMessage[] {
    return this.#consume(this.#decoder.decode(chunk, { stream: true }));
  }

  end(): SseMessage[] {
    const out = this.#consume(this.#decoder.decode());
    this.#pending = '';
    this.#event = '';
    this.#data = [];
    return out;
  }

  #consume(text: string): SseMessage[] {
    const out: SseMessage[] = [];
    let start = 0;
    if (this.#skipLeadingLF && text.length > 0) {
      if (text[0] === '\n') start = 1;
      this.#skipLeadingLF = false;
    }
    let buffer = this.#pending;
    for (let i = start; i < text.length; i++) {
      const ch = text[i];
      if (ch !== '\r' && ch !== '\n') continue;
      buffer += text.slice(start, i);
      const message = this.#line(buffer);
      if (message) out.push(message);
      buffer = '';
      if (ch === '\r') {
        if (i + 1 === text.length) this.#skipLeadingLF = true;
        else if (text[i + 1] === '\n') i++;
      }
      start = i + 1;
    }
    this.#pending = buffer + text.slice(start);
    return out;
  }

  #line(line: string): SseMessage | null {
    if (line === '') return this.#dispatch();
    if (line.startsWith(':')) return null;
    const colon = line.indexOf(':');
    const field = colon === -1 ? line : line.slice(0, colon);
    let value = colon === -1 ? '' : line.slice(colon + 1);
    if (value.startsWith(' ')) value = value.slice(1);
    switch (field) {
      case 'event':
        this.#event = value;
        break;
      case 'data':
        this.#data.push(value);
        break;
      case 'id':
        if (!value.includes('\0')) this.#lastEventId = value;
        break;
      case 'retry':
        if (/^\d+$/.test(value)) this.retryMs = Number(value);
        break;
    }
    return null;
  }

  #dispatch(): SseMessage | null {
    const event = this.#event === '' ? 'message' : this.#event;
    const data = this.#data;
    this.#event = '';
    this.#data = [];
    if (data.length === 0) return null;
    return { event, data: data.join('\n'), id: this.#lastEventId };
  }
}
