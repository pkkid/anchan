//! Tool names: the helper tools and one tool per command id.
//!
//! MCP clients differ on which characters a tool name may hold; the safe set is
//! `[a-zA-Z0-9_-]`, at most 64 long. A command id is lowercase segments joined by dots, so its
//! tool name swaps each `.` for `_` (`palette.add` is `palette_add`). Ids may hold `_` too, so
//! two ids could map to one name (`a.b_c` and `a_b.c`); [`ToolTable::new`] refuses a registry
//! where that happens, or where a name clashes with a helper. The table maps names back to
//! ids, so the mapping is reversible for every registry it accepts.

use std::collections::HashMap;

use anchan_core::Error;
use anchan_engine::{CommandSpec, Registry};

/// The longest tool name the server hands out. Several clients cap names at 64.
pub const MAX_NAME_LEN: usize = 64;

/// The tools that are not one command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Helper {
    /// `command_list`: the registry with every schema (runs `app.commands`).
    List,
    /// `command_run`: one command by id.
    Run,
    /// `command_batch`: several commands in order on the same session.
    Batch,
    /// `doc_inspect`: the open Snap document (runs `snap.inspect`).
    Inspect,
    /// `render_preview`: the Snap document as a PNG image, size capped (runs `snap.render`).
    Preview,
}

impl Helper {
    /// Every helper, in the order `tools/list` shows them.
    pub const ALL: [Helper; 5] = [
        Helper::List,
        Helper::Run,
        Helper::Batch,
        Helper::Inspect,
        Helper::Preview,
    ];

    /// The tool name.
    pub const fn name(self) -> &'static str {
        match self {
            Helper::List => "command_list",
            Helper::Run => "command_run",
            Helper::Batch => "command_batch",
            Helper::Inspect => "doc_inspect",
            Helper::Preview => "render_preview",
        }
    }
}

/// What a tool name stands for.
#[derive(Debug, Clone, Copy)]
pub enum Tool {
    /// A helper tool.
    Helper(Helper),
    /// One registered command.
    Command(&'static CommandSpec),
}

/// The tool name for a command id: each `.` becomes `_`.
pub fn tool_name(id: &str) -> String {
    id.replace('.', "_")
}

/// Whether `name` uses only `[a-zA-Z0-9_-]` and is 1 to [`MAX_NAME_LEN`] long.
pub fn is_valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_LEN
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// Every tool name of one registry, both ways.
#[derive(Debug, Clone)]
pub struct ToolTable {
    /// Names in `tools/list` order: helpers, then commands in registration order.
    order: Vec<(String, Tool)>,
    index: HashMap<String, usize>,
}

impl ToolTable {
    /// The table for a registry. Fails with `internal` when two tools would share a name or a
    /// name is not valid, which is a bug in the command table.
    pub fn new(registry: &Registry) -> Result<ToolTable, Error> {
        let mut table = ToolTable {
            order: Vec::new(),
            index: HashMap::new(),
        };
        for helper in Helper::ALL {
            table.insert(
                helper.name().to_owned(),
                Tool::Helper(helper),
                helper.name(),
            )?;
        }
        for spec in registry.iter() {
            table.insert(tool_name(spec.id), Tool::Command(spec), spec.id)?;
        }
        Ok(table)
    }

    fn insert(&mut self, name: String, tool: Tool, source: &str) -> Result<(), Error> {
        if !is_valid_name(&name) {
            return Err(Error::internal(format!(
                "`{source}` gives the tool name `{name}`, which is not 1 to {MAX_NAME_LEN} of [a-zA-Z0-9_-]"
            )));
        }
        if let Some(&i) = self.index.get(&name) {
            let other = self.order.get(i).map(|(_, t)| source_of(t)).unwrap_or("?");
            return Err(Error::internal(format!(
                "`{source}` and `{other}` both give the tool name `{name}`"
            )));
        }
        self.index.insert(name.clone(), self.order.len());
        self.order.push((name, tool));
        Ok(())
    }

    /// The tool with this name.
    pub fn get(&self, name: &str) -> Option<Tool> {
        self.index
            .get(name)
            .and_then(|&i| self.order.get(i))
            .map(|(_, tool)| *tool)
    }

    /// The command id behind a tool name, for command tools.
    pub fn command_id(&self, name: &str) -> Option<&'static str> {
        match self.get(name)? {
            Tool::Command(spec) => Some(spec.id),
            Tool::Helper(_) => None,
        }
    }

    /// Every tool, in `tools/list` order.
    pub fn iter(&self) -> impl Iterator<Item = (&str, Tool)> + '_ {
        self.order.iter().map(|(name, tool)| (name.as_str(), *tool))
    }

    /// The number of tools.
    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// Whether there are no tools (never true: the helpers are always there).
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }
}

fn source_of(tool: &Tool) -> &'static str {
    match tool {
        Tool::Helper(h) => h.name(),
        Tool::Command(spec) => spec.id,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_swap_dots() {
        assert_eq!(tool_name("palette.add"), "palette_add");
        assert_eq!(tool_name("snap.annot.add"), "snap_annot_add");
        assert_eq!(tool_name("pick.sample_image"), "pick_sample_image");
    }

    #[test]
    fn name_rules() {
        assert!(is_valid_name("command_run"));
        assert!(is_valid_name("a-b_C9"));
        for bad in ["", "a.b", "a b", "é", &"x".repeat(MAX_NAME_LEN + 1)] {
            assert!(!is_valid_name(bad), "{bad}");
        }
    }
}
