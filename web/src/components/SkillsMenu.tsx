import { Languages, Wand2, X } from "lucide-react";
import { useState } from "react";

const SKILLS = [
  {
    id: "summarize",
    label: "Summarize",
    hint: "Summarize the text I paste",
    template:
      "Summarize the following text in 5 concise bullet points, then one sentence conclusion:\\n\\n",
  },
  {
    id: "translate",
    label: "Translate",
    hint: "Translate to another language",
    template:
      "Translate the following text to English (keep tone). Reply with only the translation:\\n\\n",
  },
  {
    id: "explain-code",
    label: "Explain code",
    hint: "Explain the code I paste",
    template:
      "Explain this code: what it does, key parts, and one improvement. Use short sections:\\n\\n```\n```",
  },
  {
    id: "fix-grammar",
    label: "Fix grammar",
    hint: "Fix grammar and clarity",
    template: "Fix grammar, spelling and clarity. Reply with only the corrected text:\\n\\n",
  },
  {
    id: "outline",
    label: "Outline",
    hint: "Make an outline",
    template: "Turn the following into a clear outline with headings and bullets:\\n\\n",
  },
] as const;

export function SkillsMenu({
  onInsert,
}: {
  onInsert: (text: string) => void;
}) {
  const [open, setOpen] = useState(false);
  return (
    <div className="axo-skills-anchor">
      <button
        type="button"
        className="composer-skill"
        aria-label="Quick skills"
        title="Quick skills"
        onClick={() => setOpen((v) => !v)}
      >
        <Wand2 size={14} strokeWidth={2} />
      </button>
      {open ? (
        <div className="axo-skills-popover" role="menu">
          <div className="axo-skills-head">
            <span>Skills</span>
            <button type="button" onClick={() => setOpen(false)} aria-label="Close">
              <X size={12} />
            </button>
          </div>
          {SKILLS.map((skill) => (
            <button
              key={skill.id}
              type="button"
              role="menuitem"
              className="axo-skill-item"
              onClick={() => {
                onInsert(skill.template);
                setOpen(false);
              }}
            >
              <span className="axo-skill-icon">
                {skill.id === "translate" ? (
                  <Languages size={14} />
                ) : (
                  <Wand2 size={14} />
                )}
              </span>
              <span className="axo-skill-copy">
                <strong>{skill.label}</strong>
                <small>{skill.hint}</small>
              </span>
            </button>
          ))}
        </div>
      ) : null}
    </div>
  );
}