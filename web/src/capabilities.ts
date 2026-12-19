/**
 * What the editor tells its host it does (Kit UI protocol `ui/initialize`):
 *
 * - `ai`: it runs the host's agent steps (`ai/run`);
 * - `kdmState`: it serves the document's KDM state (`kdmState/version`, `kdmState/export`,
 *   `kdmState/import`, `kdmState/info`) and opens with the KDM state the host keeps. A co-editing
 *   host (the embed's `collaboration`) relays the KDM state to and from the document's room only
 *   for an editor that declares it: without it the table is never co-edited.
 * - `checkpoints`: it lists the host's checkpoints (section 7m) to tell a record's history before
 *   this session between them.
 */
export const CAPABILITIES = ['ai', 'kdm-state', 'checkpoints', 'presence', 'lease', 'history-authors']
