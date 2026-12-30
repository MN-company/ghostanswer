// What a Ghost plugin can use. Nothing else of the system is there: no files, no timers, no
// `process`, no `URL` or `Buffer`, no packages. The language itself is complete, up to ES2023.

/** One JSON value, as Ghost keeps it and sends it. */
export type Json = string | number | boolean | null | Json[] | { [key: string]: Json };

export interface Ghost {
  /** The values the owner chose for `settings` in plugin.json, secrets included. */
  readonly settings: Readonly<Record<string, any>>;
  /** The moment this run started, in the owner's time zone: "2026-12-30T10:00:00+01:00". */
  readonly now: string;
  /** For instance "Europe/Rome". */
  readonly timezone: string;
  /** Needs permissions.network. Only https, only the hosts named there. An action with
   *  "changes": false can only GET. */
  fetch(url: string, options?: {
    method?: "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE";
    query?: Record<string, string | number | boolean | null | undefined>;
    headers?: Record<string, string>;
    /** An object leaves as JSON. */
    body?: string | object;
  }): Promise<{ status: number; ok: boolean; headers: Record<string, string>; text(): Promise<string>; json(): Promise<any> }>;
  /** Needs permissions.tell. Writes to the owner, in their chat with themselves. */
  tell(text: string): Promise<void>;
  /** Needs permissions.draft. Proposes a message for a private chat: it leaves only if the owner writes "invia". */
  draft(chat: Chat | string, text: string, why?: string): Promise<void>;
  /** What the plugin remembers between one run and the next, up to 1 MB. */
  readonly store: {
    get(key: string): Promise<any>;
    set(key: string, value: Json): Promise<void>;
    delete(key: string): Promise<void>;
    keys(): Promise<string[]>;
  };
}

export interface Chat { id: string; name: string | null; group: boolean }
interface Event<T extends string> { id: string; type: T; at: string; chat: Chat }
export interface MessageEvent extends Event<"message"> {
  message: {
    id: string; at: string; from_me: false; sender: string; sender_name: string | null; text: string;
    /** "image", "audio", "document" and so on, or null. */
    media: string | null; file: string | null;
  };
}
/** Ghost answered by itself, or left the decision to the owner: then `reply` is its draft, if there is one. */
export interface ReplyEvent<T extends string> extends Event<T> { incoming: string; reply: string | null }
export interface CallEvent extends Event<"call_ended"> { call: { id: string; direction: string; seconds: number; connected: boolean } }

export interface Plugin {
  /** One function for each action of plugin.json, under its id. What it returns, Ghost puts into words for the owner. */
  actions?: Record<string, (input: any, ghost: Ghost) => unknown>;
  /** One function for each name in "on". */
  on?: {
    message?(event: MessageEvent, ghost: Ghost): unknown;
    replied?(event: ReplyEvent<"replied">, ghost: Ghost): unknown;
    needs_you?(event: ReplyEvent<"needs_you">, ghost: Ghost): unknown;
    call_ended?(event: CallEvent, ghost: Ghost): unknown;
  };
  /** At the time, or every so many minutes, of "schedule". */
  schedule?(ghost: Ghost): unknown;
}
