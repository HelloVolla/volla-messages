/**
 * Format a message timestamp using the user's locale and hour-cycle preference.
 * The timestamp is in milliseconds, matching the message model.
 */
export function formatMessageTime(timestamp: number, locale?: string): string {
  return new Intl.DateTimeFormat(locale, {
    hour: "numeric",
    minute: "2-digit",
  }).format(new Date(timestamp));
}
