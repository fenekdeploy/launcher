/** Whether the interface runs in the phone app (Android's WebView). */
export function onPhone(): boolean {
  return typeof navigator !== 'undefined' && navigator.userAgent.includes('Android');
}
