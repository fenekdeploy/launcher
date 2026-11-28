/** Whether a nick or a chat's name has what was typed in the search, in any case. */
export function matches(text: string, query: string): boolean {
  const wanted = query.trim().toLocaleLowerCase();
  return wanted.length === 0 || text.toLocaleLowerCase().includes(wanted);
}
