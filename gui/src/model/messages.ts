/** The app's English table supplies the keys when it is part of the TypeScript program. */
export interface MessageKeys {}
export type Key = keyof MessageKeys extends never ? string : keyof MessageKeys;

export type MessageParams = Record<string, Text>;

export interface Message {
  key: Key;
  params?: MessageParams;
}

export type Text = string | number | Message | { parts: Text[]; separator?: Text };

export function message(key: Key, params?: MessageParams): Message {
  return params ? { key, params } : { key };
}
