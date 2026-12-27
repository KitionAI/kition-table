//! The kit's own check of an agent's call: an allow-list (the agent interface standard, kition-sdk
//! `docs/standards/agent-interface.md`, test T8). Every engine command is in exactly one of three
//! sets: the agent's ([`crate::agent_write::COMMANDS`]), the commands every kit shares that an
//! agent's tools run ([`SHARED`], listed here by name), and the editor's (`agent.editorOnly` in
//! `kit.json`). An agent's call of a command in neither of the first two is refused before its
//! parameters are read, so a command the engine gains later is the editor's until it is added to
//! one of them.

/// The shared commands an agent's tools run: the whole read (`table_inspect`), the export, the
/// picture and the comments (KitCommon CM-C2a).
pub const SHARED: &[&str] = &[
    "file.inspect",
    "file.export",
    "file.render",
    "comment.list",
    "comment.add",
    "comment.reply",
    "comment.edit",
    "comment.resolve",
    "comment.move",
    "comment.delete",
];

/// Whether an agent may call `command` ([`crate::agent_write::COMMANDS`] or [`SHARED`]).
pub fn allowed(command: &str) -> bool {
    crate::agent_write::offered(command) || SHARED.contains(&command)
}

/// Refuses an agent's call of a command outside its two sets, naming the one way when
/// `agent.editorOnly` names it.
pub fn refuse_outside(command: &str) -> Result<(), String> {
    if allowed(command) {
        return Ok(());
    }
    Err(match editor_only(command) {
        Some(instead) => format!("`{command}` is the editor's, not an agent's command (agent.editorOnly): use {instead}"),
        None => format!("unknown command `{command}`: table_commands lists the commands an agent runs"),
    })
}

/// What `agent.editorOnly` says to use instead of the closed command `command`.
pub fn editor_only(command: &str) -> Option<String> {
    let manifest: serde_json::Value = serde_json::from_str(include_str!("../../../kit.json")).ok()?;
    manifest["agent"]["editorOnly"][command].as_str().map(str::to_owned)
}
