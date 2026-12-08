"""
Converts a workflow saved by ComfyUI (the format with "nodes" and "links")
into the format that the ComfyUI server runs (one entry per node, with its
input values). 3DSage sends the result to its own hidden ComfyUI.

Usage:
    python tools/convert-workflow.py "<saved workflow.json>" src-tauri/workflows/pixal3d.json

The saved workflow must contain "widgets_values_named" on its nodes (ComfyUI
0.33 and later writes it). Run this again when the workflow changes.
"""
import json
import sys

# Nodes that hold only text for the person who reads the workflow.
TEXT_NODES = {"Note", "MarkdownNote"}
# Values the ComfyUI page keeps beside a real input; the server does not take them.
PAGE_ONLY_VALUES = {"control_after_generate", "fixed", "upload"}
# Inputs that ComfyUI requires but an older saved workflow does not contain, with ComfyUI's default value.
MISSING_DEFAULTS = {"MoGeInference": {"refine_steps": 3}}
# Nodes that only show a result on the ComfyUI page.
VIEW_NODES = {"PreviewImage", "MaskPreview", "Preview3DAdvanced", "Preview3D"}


def convert(workflow):
    if workflow.get("definitions", {}).get("subgraphs"):
        raise SystemExit("This workflow contains subgraphs; this tool does not convert them.")
    links = {link[0]: link for link in workflow["links"]}
    prompt = {}
    for node in workflow["nodes"]:
        if node["type"] in TEXT_NODES:
            continue
        if node.get("mode", 0) != 0:
            raise SystemExit(f"Node {node['id']} ({node['type']}) is muted or bypassed; this tool does not convert that.")
        inputs = dict(MISSING_DEFAULTS.get(node["type"], {}))
        for name, value in (node.get("widgets_values_named") or {}).items():
            if name not in PAGE_ONLY_VALUES:
                inputs[name] = value
        for socket in node.get("inputs", []):
            link = links.get(socket.get("link"))
            if link is not None:
                inputs[socket["name"]] = [str(link[1]), link[2]]
        entry = {"class_type": node["type"], "inputs": inputs}
        if node.get("title"):
            entry["_meta"] = {"title": node["title"]}
        prompt[str(node["id"])] = entry

    # Remove view nodes whose result no other node uses, again and again, until none is left.
    while True:
        used = {value[0] for entry in prompt.values() for value in entry["inputs"].values() if isinstance(value, list)}
        unused = [key for key, entry in prompt.items() if entry["class_type"] in VIEW_NODES and key not in used]
        if not unused:
            break
        for key in unused:
            del prompt[key]

    # Remove nodes that no saved result depends on.
    needed = set()
    stack = [key for key, entry in prompt.items() if entry["class_type"].startswith("Save")]
    while stack:
        key = stack.pop()
        if key in needed:
            continue
        needed.add(key)
        stack.extend(value[0] for value in prompt[key]["inputs"].values() if isinstance(value, list))
    return {key: prompt[key] for key in sorted(needed, key=int)}


def main():
    source, target = sys.argv[1], sys.argv[2]
    with open(source, encoding="utf-8") as file:
        prompt = convert(json.load(file))
    with open(target, "w", encoding="utf-8") as file:
        json.dump(prompt, file, indent=2)
        file.write("\n")
    for key, entry in prompt.items():
        print(key, entry["class_type"], json.dumps(entry["inputs"]))


if __name__ == "__main__":
    main()
