"""Extract Hermes tool schemas verbatim from their Python modules.

Hermes defines each tool schema as a module-level dict literal. Importing the
modules is not an option (heavy deps), so this walks the AST and evaluates the
literal with a tiny resolver for module-level constants, f-strings and ``+``.
"""
import ast
import json
import sys
from pathlib import Path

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
}


class Unresolved(Exception):
    pass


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
    raise Unresolved(type(node).__name__)


# Values that live in other modules, come from env parsing, or are guarded by
# platform checks. Resolved for the Linux target AXO builds for.
OVERRIDES = {
    "FOREGROUND_MAX_TIMEOUT": 600,
    "DEFAULT_READ_LIMIT": 2000,
    "_MACOS_SEARCH_NOTE": "",
}


def _zero_arg_function_return(tree, name, consts):
    for stmt in tree.body:
        if isinstance(stmt, ast.FunctionDef) and stmt.name == name:
            for inner in stmt.body:
                if isinstance(inner, ast.Return) and inner.value is not None:
                    return const_value(inner.value, consts)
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
            tool = value["name"]
            (out_dir / f"{tool}.json").write_text(json.dumps(value, indent=2, ensure_ascii=False) + "\n", encoding="utf-8")
            print(f"ok   {tool:16s} {len(json.dumps(value)):6d} B  <- {rel_path}:{name}")
    for item in missing:
        print("SKIP", item)


if __name__ == "__main__":
    main()
