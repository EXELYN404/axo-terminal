"""Extract Hermes tool schemas verbatim from their Python modules.

Hermes defines each tool schema as a module-level dict literal. Importing the
modules is not an option (heavy deps), so this walks the AST and evaluates the
literal with a tiny resolver for module-level constants, f-strings and ``+``.
"""
import ast
import json
import sys
from pathlib import Path

# delegate_task is the only schema Hermes rewrites per call. AXO joins parallel
# children inside the call, so it ships Hermes' own "one-shot" variant:
# same structure minus live control (action/subagent_id/message) and `group`,
# and the delivery paragraph replaced by the joined wording. Everything else is
# byte-identical.
DELEGATE_ONESHOT = {
    "path": "tools/delegate_task_tool.py",
    "drop_params": ("action", "subagent_id", "message"),
    "drop_task_fields": ("group",),
}

TARGETS = {
    "tools/terminal_tool.py": ["TERMINAL_SCHEMA"],
    "tools/builtin/files/tool.py": [
        "READ_FILE_SCHEMA",
        "WRITE_FILE_SCHEMA",
        "PATCH_SCHEMA",
        "SEARCH_FILES_SCHEMA",
    ],
    "tools/web_tools.py": ["WEB_SEARCH_SCHEMA", "WEB_EXTRACT_SCHEMA"],
    "tools/memory_tool.py": ["MEMORY_SCHEMA"],
    "tools/skills_tool.py": ["SKILLS_LIST_SCHEMA", "SKILL_VIEW_SCHEMA"],
    "tools/skill_manager_tool.py": ["SKILL_MANAGE_SCHEMA"],
    "tools/session_search_tool.py": ["SESSION_SEARCH_SCHEMA"],
    "tools/todo_tool.py": ["TODO_SCHEMA"],
    "tools/delegate_task_tool.py": ["DELEGATE_TASK_SCHEMA"],
    "tools/cronjob_tools.py": ["CRONJOB_SCHEMA"],
}


class Unresolved(Exception):
    pass


# Schema fragments Hermes builds with tiny local helpers. Each entry mirrors the
# helper's body so the extracted dict is byte-identical to what the model sees.
def _p(type_, description, **extra):
    """tools/delegate_task_tool.py:_p"""
    return {"type": type_, **extra, "description": description}


def _op_schema(action, props, required):
    """tools/skill_manager_tool.py:_op_schema (one per-action branch)."""
    return {
        "type": "object",
        "additionalProperties": False,
        "properties": {"name": {"type": "string"}, "action": {"type": "string", "enum": [action]}, **props},
        "required": ["name", "action", *required],
    }


BUILDERS = {"_p": _p, "_op_schema": _op_schema}


def const_value(node, consts, depth=0):
    if depth > 25:
        raise Unresolved("too deep")
    if isinstance(node, ast.Constant):
        return node.value
    if isinstance(node, ast.Name):
        if node.id in consts:
            return consts[node.id]
        raise Unresolved(node.id)
    if isinstance(node, ast.JoinedStr):
        out = []
        for part in node.values:
            if isinstance(part, ast.FormattedValue):
                out.append(str(const_value(part.value, consts, depth + 1)))
            else:
                out.append(str(const_value(part, consts, depth + 1)))
        return "".join(out)
    if isinstance(node, ast.BinOp) and isinstance(node.op, ast.Add):
        return const_value(node.left, consts, depth + 1) + const_value(node.right, consts, depth + 1)
    if isinstance(node, ast.Dict):
        result = {}
        for key, value in zip(node.keys, node.values):
            if key is None:  # {**other}
                result.update(const_value(value, consts, depth + 1))
                continue
            try:
                hash_key = const_value(key, consts, depth + 1)
            except Unresolved:
                raise
            result[hash_key] = const_value(value, consts, depth + 1)
        return result
    if isinstance(node, (ast.List, ast.Tuple)):
        return [const_value(item, consts, depth + 1) for item in node.elts]
    if isinstance(node, ast.UnaryOp) and isinstance(node.op, ast.USub):
        return -const_value(node.operand, consts, depth + 1)
    if isinstance(node, ast.Call) and not node.args and not node.keywords and isinstance(node.func, ast.Name):
        return _zero_arg_function_return(ROOT_TREE, node.func.id, consts)
    if isinstance(node, ast.Call) and isinstance(node.func, ast.Name):
        builder = BUILDERS.get(node.func.id)
        if builder is not None:
            args = [const_value(arg, consts, depth + 1) for arg in node.args]
            kwargs = {kw.arg: const_value(kw.value, consts, depth + 1) for kw in node.keywords if kw.arg}
            return builder(*args, **kwargs)
        # A module-level helper with a single return, e.g.
        # `_script_description("the profile HERMES_HOME")`.
        args = [const_value(arg, consts, depth + 1) for arg in node.args]
        return _function_return(ROOT_TREE, node.func.id, args, consts)
    raise Unresolved(type(node).__name__)


# Values that live in other modules, come from env parsing, or are guarded by
# platform checks. Resolved for the Linux target AXO builds for.
OVERRIDES = {
    "FOREGROUND_MAX_TIMEOUT": 600,
    # Imported from agent/skill_utils.py; the default width keeps the schema bytes.
    "SKILL_PROMPT_DESC_LIMIT": 60,
    # Imported from tools/delegate_tool_tasks.py.
    "_MAX_TASK_IMAGES": 8,
    "DEFAULT_READ_LIMIT": 2000,
    "_MACOS_SEARCH_NOTE": "",
}


def _zero_arg_function_return(tree, name, consts):
    for stmt in tree.body:
        if isinstance(stmt, ast.FunctionDef) and stmt.name == name:
            # Bind the signature defaults so a helper that formats a constant
            # (`f"max {desc_limit} chars"`) resolves the same way it runs.
            scope = dict(consts)
            args = stmt.args
            for arg, default in zip(args.args[len(args.args) - len(args.defaults):], args.defaults):
                try:
                    scope[arg.arg] = const_value(default, consts)
                except Unresolved:
                    pass
            for inner in stmt.body:
                if isinstance(inner, ast.Return) and inner.value is not None:
                    return const_value(inner.value, scope)
    raise Unresolved(name)


def _function_return(tree, name, args, consts):
    for stmt in tree.body:
        if isinstance(stmt, ast.FunctionDef) and stmt.name == name:
            scope = dict(consts)
            params = [arg.arg for arg in stmt.args.args]
            if len(params) != len(args):
                raise Unresolved(f"{name}/{len(args)} args")
            scope.update(dict(zip(params, args)))
            for inner in stmt.body:
                if isinstance(inner, ast.Return) and inner.value is not None:
                    return const_value(inner.value, scope)
    raise Unresolved(name)


def module_consts(tree):
    consts = dict(OVERRIDES)
    for stmt in tree.body:
        if not isinstance(stmt, ast.Assign) or len(stmt.targets) != 1:
            continue
        target = stmt.targets[0]
        if not isinstance(target, ast.Name):
            continue
        try:
            consts[target.id] = const_value(stmt.value, consts)
        except (Unresolved, RecursionError, TypeError):
            continue
    return consts


ROOT_TREE = None


def extract(root, rel_path, names):
    global ROOT_TREE
    tree = ast.parse((root / rel_path).read_text(encoding="utf-8"))
    ROOT_TREE = tree
    consts = module_consts(tree)
    found = {}
    for stmt in tree.body:
        target = None
        value = None
        if isinstance(stmt, ast.Assign) and len(stmt.targets) == 1 and isinstance(stmt.targets[0], ast.Name):
            target, value = stmt.targets[0].id, stmt.value
        elif isinstance(stmt, ast.AnnAssign) and isinstance(stmt.target, ast.Name) and stmt.value is not None:
            target, value = stmt.target.id, stmt.value
        if target in names:
            try:
                found[target] = const_value(value, consts)
            except Unresolved as exc:
                found[target] = f"UNRESOLVED: {exc}"
    return found


def oneshot_description(consts, restrictions_rule):
    # _DESCRIPTION_HEAD still holds the raw {delivery} template.
    head = consts["_DESCRIPTION_HEAD"].replace(
        consts["_DESCRIPTION_DELIVERY"], consts["_ONESHOT_DESCRIPTION_DELIVERY"]
    )
    return head + restrictions_rule + consts["_DESCRIPTION_TAIL"]


def apply_delegate_oneshot(tool, root):
    tree = ast.parse((root / DELEGATE_ONESHOT["path"]).read_text(encoding="utf-8"))
    consts = module_consts(tree)
    # Children of a depth-1 tree cannot delegate further, so Hermes states the
    # long list; keep its exact wording.
    tool["description"] = oneshot_description(
        consts, "- Children cannot call delegate_task, clarify, memory, or cronjob.\n")
    params = tool["parameters"]
    params["properties"] = {
        key: value for key, value in params["properties"].items() if key not in DELEGATE_ONESHOT["drop_params"]
    }
    items = params["properties"]["tasks"]["items"]
    items["properties"] = {
        key: value for key, value in items["properties"].items() if key not in DELEGATE_ONESHOT["drop_task_fields"]
    }
    items["required"] = [key for key in items["required"] if key not in DELEGATE_ONESHOT["drop_task_fields"]]
    return tool


def main():
    root = Path(sys.argv[1])
    out_dir = Path(sys.argv[2])
    out_dir.mkdir(parents=True, exist_ok=True)
    missing = []
    for rel_path, names in TARGETS.items():
        got = extract(root, rel_path, names)
        for name in names:
            value = got.get(name)
            if not isinstance(value, dict):
                missing.append(f"{rel_path}:{name} -> {value or 'not found'}")
                continue
            if "name" not in value or "parameters" not in value:
                missing.append(f"{rel_path}:{name} -> incomplete")
                continue
            if name == "DELEGATE_TASK_SCHEMA":
                value = apply_delegate_oneshot(value, root)
            tool = value["name"]
            (out_dir / f"{tool}.json").write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            print(f"ok   {tool:16s} {len(json.dumps(value)):6d} B  <- {rel_path}:{name}")
    for item in missing:
        print("SKIP", item)


if __name__ == "__main__":
    main()
