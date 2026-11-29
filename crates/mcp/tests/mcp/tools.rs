//! Tools: one per command, names, schemas, hints, confirm, the envelope and the helpers.

use std::collections::BTreeSet;

use proptest::prelude::*;
use serde_json::{Value, json};
use shade_core::ErrorCode;
use shade_engine::{CommandSpec, Effect, Registry, Session};
use shade_mcp::names::{MAX_NAME_LEN, is_valid_name};
use shade_mcp::server::INVALID_PARAMS;
use shade_mcp::{Helper, Server, ToolTable, hints, tool_name};

use crate::support::{ask, builtin, call, error_code, spec, test_server};

fn tool_list(server: &mut Server) -> Vec<Value> {
    let r = ask(server, "tools/list", json!({}));
    r["result"]["tools"].as_array().unwrap().clone()
}

#[test]
fn every_registered_command_is_a_tool() {
    let session = Session::new().unwrap();
    let ids: Vec<&str> = session.registry().iter().map(|s| s.id).collect();
    let mut server = builtin();
    let tools = tool_list(&mut server);
    let names: Vec<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), ids.len() + Helper::ALL.len());
    for helper in Helper::ALL {
        assert!(names.contains(&helper.name()), "{}", helper.name());
    }
    for id in &ids {
        let name = tool_name(id);
        assert!(names.contains(&name.as_str()), "{id}");
        // Reversible: the table maps the name back to the id.
        assert_eq!(server.tools().command_id(&name), Some(*id));
    }
    let unique: BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(unique.len(), names.len(), "tool names must be unique");
}

#[test]
fn tools_are_well_formed() {
    let mut server = builtin();
    let session = Session::new().unwrap();
    for tool in tool_list(&mut server) {
        let name = tool["name"].as_str().unwrap();
        assert!(is_valid_name(name) && name.len() <= MAX_NAME_LEN, "{name}");
        assert!(tool["title"].is_string(), "{name}");
        assert!(tool["description"].is_string(), "{name}");
        let schema = &tool["inputSchema"];
        assert_eq!(schema["type"], "object", "{name}");
        assert!(schema.get("$schema").is_none(), "{name}");
        let annotations = &tool["annotations"];
        for hint in [
            "readOnlyHint",
            "destructiveHint",
            "idempotentHint",
            "openWorldHint",
        ] {
            assert!(annotations[hint].is_boolean(), "{name} {hint}");
        }
        if let Some(id) = server.tools().command_id(name) {
            let spec = session.registry().get(id).unwrap();
            let mut expected = hints(spec.effect);
            expected["title"] = json!(spec.label);
            assert_eq!(annotations, &expected, "{name}");
            assert_eq!(tool["title"], spec.label);
            // The params schema is the command's, less `$schema` and `title`.
            let mut params = serde_json::to_value((spec.params.schema)()).unwrap();
            let params = params.as_object_mut().unwrap();
            params.remove("$schema");
            params.remove("title");
            if spec.effect != Effect::Destructive {
                assert_eq!(schema, &Value::Object(params.clone()), "{name}");
            }
        }
    }
}

#[test]
fn hints_follow_the_effect() {
    let q = hints(Effect::Query);
    assert_eq!(q["readOnlyHint"], true);
    assert_eq!(q["idempotentHint"], true);
    assert_eq!(q["destructiveHint"], false);
    let d = hints(Effect::Destructive);
    assert_eq!(d["readOnlyHint"], false);
    assert_eq!(d["destructiveHint"], true);
    for e in [Effect::Write, Effect::System] {
        assert_eq!(hints(e)["readOnlyHint"], false);
        assert_eq!(hints(e)["destructiveHint"], false);
    }
}

#[test]
fn destructive_tools_require_confirm() {
    let mut server = test_server();
    let tools = tool_list(&mut server);
    let wipe = tools.iter().find(|t| t["name"] == "test_wipe").unwrap();
    assert_eq!(wipe["annotations"]["destructiveHint"], true);
    assert!(
        wipe["inputSchema"]["required"]
            .as_array()
            .unwrap()
            .contains(&json!("confirm"))
    );
    assert_eq!(wipe["inputSchema"]["properties"]["confirm"]["const"], true);
    assert!(wipe["description"].as_str().unwrap().contains("confirm"));
    let look = tools.iter().find(|t| t["name"] == "test_look").unwrap();
    assert_eq!(look["annotations"]["readOnlyHint"], true);
    assert!(look["inputSchema"].get("required").is_none());

    // Without confirm the engine answers needs_confirm, through every way in.
    for result in [
        call(&mut server, "test_wipe", json!({})),
        call(&mut server, "test_wipe", json!({"confirm": false})),
        call(&mut server, "command_run", json!({"id": "test.wipe"})),
    ] {
        assert_eq!(result["isError"], true);
        assert_eq!(
            result["structuredContent"]["error"]["code"],
            "needs_confirm"
        );
    }
    let result = call(&mut server, "test_wipe", json!({"confirm": true}));
    assert_eq!(result["isError"], false);
    assert_eq!(
        result["structuredContent"],
        json!({"ok": true, "result": {"wiped": true}})
    );
}

#[test]
fn results_carry_the_envelope() {
    let mut server = builtin();
    let ok = call(&mut server, "app_about", json!({}));
    assert_eq!(ok["isError"], false);
    assert_eq!(ok["structuredContent"]["ok"], true);
    assert_eq!(ok["structuredContent"]["result"]["name"], "Shade");
    let text: Value = serde_json::from_str(ok["content"][0]["text"].as_str().unwrap()).unwrap();
    assert_eq!(ok["content"][0]["type"], "text");
    assert_eq!(text, ok["structuredContent"]);

    // Absent arguments mean {}.
    let r = ask(&mut server, "tools/call", json!({"name": "app_about"}));
    assert_eq!(r["result"]["structuredContent"], ok["structuredContent"]);

    let bad = call(&mut server, "app_about", json!({"x": 1}));
    assert_eq!(bad["isError"], true);
    assert_eq!(bad["structuredContent"]["error"]["code"], "bad_params");

    let unknown = call(&mut server, "command_run", json!({"id": "app.abuot"}));
    assert_eq!(unknown["isError"], true);
    assert_eq!(
        unknown["structuredContent"]["error"]["code"],
        "unknown_command"
    );
    assert_eq!(
        unknown["structuredContent"]["error"]["suggestions"][0],
        "app.about"
    );
}

#[test]
fn bad_tool_calls_are_protocol_errors() {
    let mut server = builtin();
    for params in [
        json!({"name": "nope_nope"}),
        json!({"name": "app.about"}),
        json!({"name": 3}),
        json!({}),
        json!({"name": "app_about", "arguments": [1]}),
        json!({"name": "app_about", "arguments": "x"}),
    ] {
        let r = ask(&mut server, "tools/call", params.clone());
        assert_eq!(error_code(&r), INVALID_PARAMS, "{params}");
    }
    let r = ask(&mut server, "tools/call", json!({"name": "nope_nope"}));
    assert!(
        r["error"]["message"]
            .as_str()
            .unwrap()
            .contains("nope_nope")
    );
}

#[test]
fn command_list_runs_app_commands() {
    let mut server = builtin();
    let all = call(&mut server, "command_list", json!({}));
    let expected = Session::new()
        .unwrap()
        .execute_envelope("app.commands", Value::Null);
    assert_eq!(
        all["structuredContent"],
        serde_json::to_value(expected).unwrap()
    );
    let some = call(&mut server, "command_list", json!({"filter": "about"}));
    let list = some["structuredContent"]["result"]["commands"]
        .as_array()
        .unwrap();
    assert_eq!(list.len(), 1);
    assert_eq!(list[0]["id"], "app.about");
    let bad = call(&mut server, "command_list", json!({"filter": 1}));
    assert_eq!(bad["isError"], true);
    assert_eq!(bad["structuredContent"]["error"]["code"], "bad_params");
}

#[test]
fn command_batch_runs_steps_in_order() {
    let mut server = test_server();
    let steps = json!([
        {"id": "test.look"},
        {"id": "test.wipe"},
        {"id": "test.write_it", "params": {}},
    ]);
    let stopped = call(&mut server, "command_batch", json!({"steps": steps}));
    assert_eq!(stopped["isError"], true);
    let content = &stopped["structuredContent"];
    assert_eq!(content["ok"], false);
    let ran = content["steps"].as_array().unwrap();
    assert_eq!(ran.len(), 2);
    assert_eq!(ran[0], json!({"ok": true, "result": {"done": true}}));
    assert_eq!(ran[1]["error"]["code"], "needs_confirm");

    let all = call(
        &mut server,
        "command_batch",
        json!({"steps": steps, "keep_going": true}),
    );
    assert_eq!(
        all["structuredContent"]["steps"].as_array().unwrap().len(),
        3
    );

    let fine = call(
        &mut server,
        "command_batch",
        json!({"steps": [{"id": "test.look"}, {"id": "test.wipe", "params": {"confirm": true}}]}),
    );
    assert_eq!(fine["isError"], false);
    assert_eq!(fine["structuredContent"]["ok"], true);

    let empty = call(&mut server, "command_batch", json!({"steps": []}));
    assert_eq!(empty["structuredContent"], json!({"ok": true, "steps": []}));

    for bad in [
        json!({}),
        json!({"steps": [{"params": {}}]}),
        json!({"steps": [], "x": 1}),
    ] {
        let r = call(&mut server, "command_batch", bad.clone());
        assert_eq!(r["isError"], true, "{bad}");
        assert_eq!(
            r["structuredContent"]["error"]["code"], "bad_params",
            "{bad}"
        );
    }
}

#[test]
fn command_batch_stops_after_quit() {
    let mut server = builtin();
    let r = call(
        &mut server,
        "command_batch",
        json!({"steps": [{"id": "app.quit"}, {"id": "app.about"}]}),
    );
    assert_eq!(r["structuredContent"]["steps"].as_array().unwrap().len(), 1);
    assert!(server.quit_requested());
}

fn leak(id: String) -> &'static CommandSpec {
    Box::leak(Box::new(spec(Box::leak(id.into_boxed_str()))))
}

#[test]
fn colliding_names_are_refused() {
    for pair in [
        ["a.b_c", "a_b.c"],
        ["command.list", "app.about"],
        ["command.run", "x.y"],
    ] {
        let specs = pair.map(|id| leak(id.to_owned()));
        let registry = Registry::from_specs(specs).unwrap();
        let err = ToolTable::new(&registry).unwrap_err();
        assert_eq!(err.code, ErrorCode::Internal, "{pair:?}");
        assert!(err.message.contains("both give"), "{}", err.message);
        let err = Server::new(Session::with_registry(registry)).err().unwrap();
        assert_eq!(err.code, ErrorCode::Internal);
    }
    let long = leak(format!("a.{}", "b".repeat(MAX_NAME_LEN)));
    let registry = Registry::from_specs([long]).unwrap();
    assert!(ToolTable::new(&registry).is_err());
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(shade_core::testing::proptest_cases()))]

    /// For any registry the table accepts, every name maps back to its id, and names are
    /// unique. A registry it refuses really has two ids with one name (or a helper's name).
    #[test]
    fn names_are_reversible(ids in prop::collection::btree_set("[a-c][a-c_]{0,3}(\\.[a-c][a-c_]{0,3}){1,2}", 1..8)) {
        let specs: Vec<&'static CommandSpec> = ids.iter().map(|id| leak(id.clone())).collect();
        let registry = Registry::from_specs(specs).unwrap();
        let names: BTreeSet<String> = ids.iter().map(|id| tool_name(id)).collect();
        match ToolTable::new(&registry) {
            Ok(table) => {
                prop_assert_eq!(table.len(), ids.len() + Helper::ALL.len());
                for id in &ids {
                    prop_assert_eq!(table.command_id(&tool_name(id)), Some(id.as_str()));
                }
            }
            Err(_) => prop_assert!(names.len() < ids.len()),
        }
    }
}
