// The histories of the chats opened last, so switching back shows the chat at once while it is read
// again from disk (T-170). Memory only; the oldest is dropped past the limit.

const LIMIT = 8;

export function createTranscriptCache<T>(limit = LIMIT) {
  const entries = new Map<string, T>();
  return {
    get: (key: string): T | undefined => entries.get(key),
    set(key: string, value: T): void {
      entries.delete(key);
      entries.set(key, value);
      const oldest = entries.keys().next().value;
      if (entries.size > limit && oldest !== undefined) entries.delete(oldest);
    },
  };
}
