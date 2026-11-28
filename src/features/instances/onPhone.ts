/** Whether the launcher runs on a phone, where the game has touch controls. */
export const onPhone = () =>
  typeof navigator !== 'undefined' && navigator.userAgent.includes('Android');
