//! Cursor Agent CLI (`cursor-agent` / `agent`) in headless print mode.
//!
//! Distinct from the Cursor **editor** (`cursor` under `resources/app/bin`), which cannot build.
//! Auth stays in the CLI (`agent login` or `CURSOR_API_KEY`). MCP is loaded from the project
//! `.cursor/mcp.json` (merged for each run), not from a Claude-style `--mcp-config` argv.

use super::*;
use std::collections::BTreeMap;

/// Cursor Agent CLI as a Craft Anything builder harness.
pub struct CursorAgent;

impl AgentAdapter for CursorAgent {
    fn ids(&self) -> &'static [&'static str] {
        &["cursor-agent", "cursor-cli"]
    }

    fn answers_questions(&self) -> bool {
        true
    }

    fn resumes(&self) -> bool {
        true
    }

    fn prompt_on_stdin(&self) -> bool {
        true
    }

    fn stdin_text(&self, preamble: &str, prompt: &str) -> String {
        format!("{preamble}{prompt}")
    }

    fn streams_json(&self) -> bool {
        true
    }

    fn plain_fallback(&self) -> bool {
        false
    }

    fn required_flags(&self) -> (&'static [&'static str], &'static [&'static str]) {
        (&["--help"], &["--print", "--output-format", "--approve-mcps", "--trust"])
    }

    fn missing_flags_error(&self) -> Option<(&'static str, &'static str)> {
        Some((
            "This Cursor Agent CLI is too old for Craft Anything's headless builder flags.",
            "Install or update Cursor Agent CLI (`irm https://cursor.com/install?win32=true | iex` on Windows), then try again.",
        ))
    }

    fn offers_own_default(&self) -> bool {
        true
    }

    fn model_in_use(&self, options: Option<&BackendOptions>) -> Option<String> {
        Some(options.and_then(|o| o.cli_model.clone()).unwrap_or_else(|| "Cursor Agent default".into()))
    }

    fn model_choices(&self, _config: &BackendConfig, _options: &BackendOptions) -> Result<Vec<String>, ToolError> {
        Ok(vec![crate::anthropic::CLAUDE_CODE_DEFAULT.to_string()])
    }

    fn check_tool_server(&self, stop: &CancelToken) -> Result<(), ToolError> {
        cli_can_start(craft_anything_platform::self_cli_path().as_deref(), stop)
    }

    fn check_remote_tool_server(&self, host: &str, stop: &CancelToken) -> Result<(), ToolError> {
        remote_check(host, Some(stop))
    }

    /// Clean room is held by project `.cursor/cli.json` denials (native Shell/Read/Write/WebFetch)
    /// plus Craft MCP `--clean-room`; Cursor has no Claude-style permission-prompt tool.
    fn validate_access(&self, _access: Access) -> Result<(), ToolError> {
        Ok(())
    }

    /// Temp file whose name carries `craft-anything` so grants tests see the server; live runs also
    /// merge into the project `.cursor/mcp.json` via [`args`](Self::args).
    fn mcp_env(&self, mcp: &McpCommand, _access: Access) -> Result<Option<(&'static str, String)>, ToolError> {
        let content = mcp_file_body(mcp);
        let path = std::env::temp_dir().join(mcp_file_name(&content));
        craft_anything_platform::fs::write_atomic_private(&path, content.as_bytes())?;
        Ok(Some(("CRAFT_ANYTHING_CURSOR_MCP", path.to_string_lossy().into_owned())))
    }

    fn args(&self, cx: &ArgsCx) -> Vec<String> {
        if let Some(workspace) = cx.workspace {
            if let Err(e) = merge_project_mcp(workspace, cx.mcp) {
                log::warn!("Cursor Agent: could not merge project .cursor/mcp.json: {e}");
            }
            // Allow Craft MCP without interactive approval; deny native tools in Clean room
            // (deny still wins under `--force`). Deep runs clear those denials again.
            if let Err(e) = merge_project_cli_permissions(workspace, cx.reads_checked) {
                log::warn!("Cursor Agent: could not merge project .cursor/cli.json: {e}");
            }
        }
        let mut a = Vec::new();
        a.extend(["-p".into(), "--output-format".into(), "stream-json".into()]);
        a.push("--approve-mcps".into());
        a.push("--trust".into());
        if cx.question {
            a.extend(["--mode".into(), "ask".into()]);
        } else if cx.builder || cx.reads_checked {
            // Print mode cannot interactively approve tools. `--force` still respects deny rules,
            // so Clean room keeps native Shell/Read/Write off while Craft MCP (allowlisted) runs.
            a.push("--force".into());
        }
        if let Some(model) = cx.options.cli_model.as_deref().filter(|m| !m.trim().is_empty()) {
            a.extend(["--model".into(), model.to_string()]);
        }
        if let Some(id) = cx.resume {
            a.extend(["--resume".into(), id.to_string()]);
        }
        if let Some(dir) = cx.workspace {
            a.extend(["--workspace".into(), dir.display().to_string()]);
        }
        a.extend(cx.options.args.iter().cloned());
        a
    }

    fn signed_in(&self, program: &str) -> Option<bool> {
        self.sign_in(program).map(|s| s.signed_in)
    }

    fn sign_in(&self, program: &str) -> Option<crate::billing::SignIn> {
        let out = Process::new(program).args(["status"]).timeout(Duration::from_secs(15)).stdout_cap(16 * 1024).run().ok()?;
        let text = format!("{}\n{}", out.stdout_text(), out.stderr_text());
        let lower = text.to_ascii_lowercase();
        let not_logged = lower.contains("not logged in") || lower.contains("authentication required");
        let key_set = std::env::var_os("CURSOR_API_KEY").is_some_and(|v| !v.is_empty());
        let signed_in = !not_logged || key_set;
        Some(crate::billing::SignIn::bare(signed_in))
    }

    fn sign_in_fix(&self) -> Option<String> {
        Some(
            "Run `agent login` (or `cursor-agent login`) in a terminal and finish browser sign-in, or set CURSOR_API_KEY for the Craft Anything process, then Check again."
                .into(),
        )
    }

    fn signed_in_before(&self) -> bool {
        // Presence of login state without reading credential contents.
        dirs::home_dir().is_some_and(|h| h.join(".cursor").join("cli-config.json").is_file())
            || std::env::var_os("CURSOR_API_KEY").is_some_and(|v| !v.is_empty())
    }

    /// Cursor Agent `stream-json` NDJSON (system/init, assistant, tool_call, result).
    fn parse(&self, p: &mut StreamParser, v: &Value) -> Vec<AgentEvent> {
        let mut out = Vec::new();
        let s = |k: &str| v.get(k).and_then(Value::as_str).unwrap_or_default().to_string();
        if let Some(id) = v.get("session_id").and_then(Value::as_str) {
            p.session_id = Some(id.to_string());
            if p.run_session.is_none() {
                p.run_session = Some(id.to_string());
            }
        }
        match s("type").as_str() {
            "system" if s("subtype") == "init" => {
                if let Some(model) = v.get("model").and_then(Value::as_str).filter(|m| !m.is_empty()) {
                    out.push(AgentEvent::Status { text: format!("Cursor Agent model: {model}") });
                }
            }
            "assistant" => {
                // Default (no `--stream-partial-output`): each event is one complete segment.
                // With partial streaming: keep deltas (`timestamp_ms`, no `model_call_id`);
                // skip buffered flushes that duplicate text (`model_call_id` set).
                if v.get("model_call_id").is_some() {
                    // duplicate flush before a tool call
                } else {
                    for b in v.pointer("/message/content").and_then(Value::as_array).cloned().unwrap_or_default() {
                        if b.get("type").and_then(Value::as_str) == Some("text") {
                            let text = b.get("text").and_then(Value::as_str).unwrap_or_default();
                            if !text.is_empty() {
                                out.push(AgentEvent::TextDelta { text: text.to_string() });
                            }
                        }
                    }
                }
            }
            "tool_call" => {
                let id = s("call_id");
                let (name, input) = tool_call_name_and_input(v.get("tool_call").unwrap_or(&Value::Null));
                match s("subtype").as_str() {
                    "started" if !id.is_empty() && !p.tool_names.contains_key(&id) => {
                        out.push(p.started(&id, &name, input));
                    }
                    "completed" if !id.is_empty() => {
                        let (ok, text) = tool_call_result(v.get("tool_call").unwrap_or(&Value::Null));
                        out.push(p.finished(&id, ok, &text));
                    }
                    _ => {}
                }
            }
            "result" => {
                p.saw_result = true;
                if let Some(ms) = v.get("duration_ms").and_then(Value::as_u64) {
                    out.push(AgentEvent::Status { text: format!("Cursor Agent finished in {ms} ms") });
                }
                let subtype = s("subtype");
                let is_error = subtype == "error" || v.get("is_error").and_then(Value::as_bool).unwrap_or(false);
                if is_error {
                    p.failure.get_or_insert(TurnFailure::new(FailureKind::Unknown));
                    let why = if s("result").is_empty() { subtype } else { s("result") };
                    out.push(AgentEvent::Error {
                        message: if why.is_empty() { "Cursor Agent stopped with an error.".into() } else { format!("Cursor Agent stopped: {why}") },
                        remediation: self.sign_in_fix().filter(|_| why.to_ascii_lowercase().contains("auth")),
                        log: None,
                    });
                }
            }
            _ => {}
        }
        out
    }

    fn parse_stderr(&self, p: &mut StreamParser, line: &str) -> Vec<AgentEvent> {
        let lower = line.trim().to_ascii_lowercase();
        if lower.contains("authentication required") || lower.contains("not logged in") {
            p.failure = Some(TurnFailure::new(FailureKind::Authentication));
            return vec![AgentEvent::Error { message: "Cursor Agent is not signed in.".into(), remediation: self.sign_in_fix(), log: None }];
        }
        Vec::new()
    }
}

fn mcp_server_entry(mcp: &McpCommand) -> Value {
    json!({
        "command": mcp.command,
        "args": mcp.args,
    })
}

fn mcp_file_body(mcp: &McpCommand) -> String {
    json!({ "mcpServers": { MCP_NAME: mcp_server_entry(mcp) } }).to_string()
}

fn mcp_file_name(content: &str) -> String {
    use std::hash::{Hash, Hasher};
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut hash);
    format!("craft-anything-cursor-{:016x}.json", hash.finish())
}

/// Permission token that lets print/ask mode run Craft MCP without a "User rejected MCP" stall.
const CRAFT_MCP_ALLOW: &str = "Mcp(craft-anything:*)";

/// Native Cursor tools that Clean room must keep off the original (deny wins under `--force`).
const CLEAN_ROOM_DENY: &[&str] = &["Shell(*)", "Read(*)", "Write(*)", "WebFetch(*)"];

/// Read a Cursor JSON/JSONC object from `path`, or `fallback` when missing/unparseable.
fn read_cursor_json_object(path: &Path, fallback: Value) -> Result<Value, ToolError> {
    if !path.is_file() {
        return Ok(fallback);
    }
    let text = std::fs::read_to_string(path).map_err(|e| ToolError::io(format!("read {}", path.display()), e))?;
    // JSONC: strip // line comments lightly so existing Cursor files still parse.
    let stripped: String = text.lines().map(|line| line.split("//").next().unwrap_or(line).to_string()).collect::<Vec<_>>().join("\n");
    Ok(serde_json::from_str(&stripped).unwrap_or(fallback))
}

/// Merge Craft Anything's stdio MCP server into `{workspace}/.cursor/mcp.json`, preserving other servers.
fn merge_project_mcp(workspace: &Path, mcp: &McpCommand) -> Result<(), ToolError> {
    let dir = workspace.join(".cursor");
    std::fs::create_dir_all(&dir).map_err(|e| ToolError::io(format!("create {}", dir.display()), e))?;
    let path = dir.join("mcp.json");
    let mut root = read_cursor_json_object(&path, json!({ "mcpServers": {} }))?;
    let servers = root.as_object_mut().ok_or_else(|| ToolError::invalid("Project .cursor/mcp.json root must be an object."))?;
    let entry = servers.entry("mcpServers".to_string()).or_insert_with(|| json!({}));
    let map = entry.as_object_mut().ok_or_else(|| ToolError::invalid("Project .cursor/mcp.json mcpServers must be an object."))?;
    map.insert(MCP_NAME.to_string(), mcp_server_entry(mcp));
    // Stable key order for readable diffs.
    let ordered: BTreeMap<String, Value> = map.iter().map(|(k, v)| (k.clone(), v.clone())).collect();
    *entry = json!(ordered);
    let pretty = serde_json::to_string_pretty(&root).map_err(|e| ToolError::invalid(format!("Could not write mcp.json: {e}")))?;
    craft_anything_platform::fs::write_atomic(&path, format!("{pretty}\n").as_bytes())?;
    Ok(())
}

fn string_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| a.iter().filter_map(Value::as_str).map(str::to_string).collect())
        .unwrap_or_default()
}

/// Ensure Craft MCP is allowlisted; add or clear Clean room native-tool denials.
fn merge_project_cli_permissions(workspace: &Path, clean_room: bool) -> Result<(), ToolError> {
    let dir = workspace.join(".cursor");
    std::fs::create_dir_all(&dir).map_err(|e| ToolError::io(format!("create {}", dir.display()), e))?;
    let path = dir.join("cli.json");
    let mut root = read_cursor_json_object(&path, json!({}))?;
    let obj = root.as_object_mut().ok_or_else(|| ToolError::invalid("Project .cursor/cli.json root must be an object."))?;
    let perms = obj.entry("permissions".to_string()).or_insert_with(|| json!({}));
    let perms_obj = perms.as_object_mut().ok_or_else(|| ToolError::invalid("Project .cursor/cli.json permissions must be an object."))?;

    let mut allow = string_list(perms_obj.get("allow"));
    if !allow.iter().any(|t| t == CRAFT_MCP_ALLOW) {
        allow.push(CRAFT_MCP_ALLOW.to_string());
    }
    perms_obj.insert("allow".into(), json!(allow));

    let mut deny = string_list(perms_obj.get("deny"));
    deny.retain(|t| !CLEAN_ROOM_DENY.contains(&t.as_str()));
    if clean_room {
        for token in CLEAN_ROOM_DENY {
            deny.push((*token).to_string());
        }
    }
    perms_obj.insert("deny".into(), json!(deny));

    let pretty = serde_json::to_string_pretty(&root).map_err(|e| ToolError::invalid(format!("Could not write cli.json: {e}")))?;
    craft_anything_platform::fs::write_atomic(&path, format!("{pretty}\n").as_bytes())?;
    Ok(())
}

fn tool_call_name_and_input(tool_call: &Value) -> (String, Value) {
    let obj = match tool_call.as_object() {
        Some(o) => o,
        None => return ("tool".into(), Value::Null),
    };
    if let Some(func) = obj.get("function") {
        let name = func.get("name").and_then(Value::as_str).unwrap_or("function").to_string();
        let input = func.get("arguments").cloned().unwrap_or(Value::Null);
        return (name, input);
    }
    for (key, val) in obj {
        if let Some(name) = key.strip_suffix("ToolCall") {
            let input = val.get("args").cloned().unwrap_or(Value::Null);
            return (name.to_string(), input);
        }
    }
    ("tool".into(), Value::Null)
}

fn tool_call_result(tool_call: &Value) -> (bool, String) {
    let obj = match tool_call.as_object() {
        Some(o) => o,
        None => return (true, String::new()),
    };
    for val in obj.values() {
        if let Some(result) = val.get("result") {
            if let Some(success) = result.get("success") {
                return (true, content_text(success));
            }
            if let Some(err) = result.get("error") {
                return (false, content_text(err));
            }
            return (true, content_text(result));
        }
    }
    if let Some(func) = obj.get("function") {
        if let Some(err) = func.get("error") {
            return (false, content_text(err));
        }
        if let Some(out) = func.get("result").or_else(|| func.get("output")) {
            return (true, content_text(out));
        }
    }
    (true, String::new())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cx<'a>(options: &'a BackendOptions, mcp: &'a McpCommand, builder: bool, question: bool, workspace: Option<&'a Path>) -> ArgsCx<'a> {
        ArgsCx {
            options,
            prompt: "make a game",
            preamble: "PRE ",
            mcp,
            resume: None,
            builder,
            reads_checked: false,
            question,
            message_file: None,
            run_dir: None,
            workspace,
        }
    }

    #[test]
    fn headless_builder_args_approve_mcp_and_force() {
        let mcp = McpCommand { command: "craft-anything-cli".into(), args: vec!["mcp".into()], notes: None };
        let options = BackendOptions::default();
        let args = CursorAgent.args(&cx(&options, &mcp, true, false, None));
        assert!(args.windows(2).any(|w| w == ["--output-format", "stream-json"]));
        assert!(args.iter().any(|a| a == "--approve-mcps"));
        assert!(args.iter().any(|a| a == "--trust"));
        assert!(args.iter().any(|a| a == "--force"));
        assert!(!args.iter().any(|a| a == "--mode"));
        assert!(CursorAgent.prompt_on_stdin());
        assert!(AgentAdapters::built_in().for_agent("cursor-agent").ids().contains(&"cursor-agent"));
    }

    #[test]
    fn question_args_use_ask_mode_without_force() {
        let mcp = McpCommand { command: "craft-anything-cli".into(), args: vec!["mcp".into()], notes: None };
        let options = BackendOptions::default();
        let args = CursorAgent.args(&cx(&options, &mcp, false, true, None));
        assert!(args.windows(2).any(|w| w == ["--mode", "ask"]));
        assert!(!args.iter().any(|a| a == "--force"));
    }

    #[test]
    fn model_and_resume_are_passed_when_set() {
        let mcp = McpCommand { command: "craft-anything-cli".into(), args: vec!["mcp".into()], notes: None };
        let options = BackendOptions { cli_model: Some("gpt-5".into()), ..Default::default() };
        let mut c = cx(&options, &mcp, true, false, None);
        c.resume = Some("sess-1");
        let args = CursorAgent.args(&c);
        assert!(args.windows(2).any(|w| w == ["--model", "gpt-5"]));
        assert!(args.windows(2).any(|w| w == ["--resume", "sess-1"]));
    }

    #[test]
    fn mcp_env_names_craft_anything_in_the_path() {
        let mcp = McpCommand { command: "craft-anything-cli".into(), args: vec!["mcp".into(), "--clean-room".into()], notes: None };
        let (key, path) = CursorAgent.mcp_env(&mcp, Access::Build).unwrap().expect("mcp env");
        assert_eq!(key, "CRAFT_ANYTHING_CURSOR_MCP");
        assert!(path.contains("craft-anything"));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(text.contains("craft-anything-cli"));
        assert!(text.contains(MCP_NAME));
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn project_mcp_json_is_merged_for_the_workspace() {
        let dir = tempfile::tempdir().unwrap();
        let cursor = dir.path().join(".cursor");
        std::fs::create_dir_all(&cursor).unwrap();
        std::fs::write(cursor.join("mcp.json"), r#"{"mcpServers":{"other":{"command":"echo","args":["hi"]}}}"#).unwrap();
        let mcp = McpCommand { command: "craft-anything-cli".into(), args: vec!["mcp".into()], notes: None };
        merge_project_mcp(dir.path(), &mcp).unwrap();
        let v: Value = serde_json::from_str(&std::fs::read_to_string(cursor.join("mcp.json")).unwrap()).unwrap();
        assert_eq!(v["mcpServers"]["other"]["command"], json!("echo"));
        assert_eq!(v["mcpServers"][MCP_NAME]["command"], json!("craft-anything-cli"));
        assert_eq!(v["mcpServers"][MCP_NAME]["args"], json!(["mcp"]));
    }

    #[test]
    fn project_cli_json_allows_craft_mcp_and_toggles_clean_room_denies() {
        let dir = tempfile::tempdir().unwrap();
        let cursor = dir.path().join(".cursor");
        std::fs::create_dir_all(&cursor).unwrap();
        std::fs::write(cursor.join("cli.json"), r#"{"permissions":{"allow":["Shell(ls)"],"deny":["Shell(rm)"]}}"#).unwrap();

        merge_project_cli_permissions(dir.path(), true).unwrap();
        let clean: Value = serde_json::from_str(&std::fs::read_to_string(cursor.join("cli.json")).unwrap()).unwrap();
        let allow = clean["permissions"]["allow"].as_array().unwrap();
        assert!(allow.iter().any(|v| v.as_str() == Some("Shell(ls)")));
        assert!(allow.iter().any(|v| v.as_str() == Some(CRAFT_MCP_ALLOW)));
        let deny = clean["permissions"]["deny"].as_array().unwrap();
        assert!(deny.iter().any(|v| v.as_str() == Some("Shell(rm)")));
        for token in CLEAN_ROOM_DENY {
            assert!(deny.iter().any(|v| v.as_str() == Some(*token)), "{token}");
        }

        merge_project_cli_permissions(dir.path(), false).unwrap();
        let deep: Value = serde_json::from_str(&std::fs::read_to_string(cursor.join("cli.json")).unwrap()).unwrap();
        let deny = deep["permissions"]["deny"].as_array().unwrap();
        assert!(deny.iter().any(|v| v.as_str() == Some("Shell(rm)")));
        for token in CLEAN_ROOM_DENY {
            assert!(!deny.iter().any(|v| v.as_str() == Some(*token)), "{token} cleared for deep");
        }
        assert!(deep["permissions"]["allow"].as_array().unwrap().iter().any(|v| v.as_str() == Some(CRAFT_MCP_ALLOW)));
    }

    #[test]
    fn clean_room_analyse_passes_force_so_allowlisted_mcp_can_run() {
        let mcp = McpCommand { command: "craft-anything-cli".into(), args: vec!["mcp".into()], notes: None };
        let options = BackendOptions::default();
        let mut c = cx(&options, &mcp, false, false, None);
        c.reads_checked = true;
        let args = CursorAgent.args(&c);
        assert!(args.iter().any(|a| a == "--force"));
        assert!(!args.iter().any(|a| a == "--mode"));
    }

    #[test]
    fn stream_parser_reads_init_assistant_tools_and_result() {
        let mut p = StreamParser::new(Arc::new(CursorAgent));
        let events = CursorAgent.parse(
            &mut p,
            &json!({
                "type": "system",
                "subtype": "init",
                "session_id": "abc-123",
                "model": "Composer 1.5"
            }),
        );
        assert_eq!(p.session_id.as_deref(), Some("abc-123"));
        assert!(events.iter().any(|e| matches!(e, AgentEvent::Status { text } if text.contains("Composer"))));

        let text_events = CursorAgent.parse(
            &mut p,
            &json!({
                "type": "assistant",
                "session_id": "abc-123",
                "message": { "role": "assistant", "content": [{ "type": "text", "text": "Hello" }] }
            }),
        );
        assert!(text_events.iter().any(|e| matches!(e, AgentEvent::TextDelta { text } if text == "Hello")));

        let started = CursorAgent.parse(
            &mut p,
            &json!({
                "type": "tool_call",
                "subtype": "started",
                "call_id": "c1",
                "tool_call": { "readToolCall": { "args": { "path": "a.txt" } } },
                "session_id": "abc-123"
            }),
        );
        assert!(!started.is_empty());
        let finished = CursorAgent.parse(
            &mut p,
            &json!({
                "type": "tool_call",
                "subtype": "completed",
                "call_id": "c1",
                "tool_call": { "readToolCall": { "args": { "path": "a.txt" }, "result": { "success": { "content": "ok" } } } },
                "session_id": "abc-123"
            }),
        );
        assert!(!finished.is_empty());

        let done = CursorAgent.parse(
            &mut p,
            &json!({
                "type": "result",
                "subtype": "success",
                "result": "done",
                "duration_ms": 12,
                "session_id": "abc-123"
            }),
        );
        assert!(p.saw_result);
        assert!(done.iter().any(|e| matches!(e, AgentEvent::Status { .. })));
    }

    #[test]
    fn clean_room_and_deep_are_both_allowed() {
        assert!(CursorAgent.validate_access(Access::CleanRoomBuild).is_ok());
        assert!(CursorAgent.validate_access(Access::CleanRoomQuestion).is_ok());
        assert!(CursorAgent.validate_access(Access::Build).is_ok());
    }
}
