//! Skills: `skills_list`, `skill_view`, `skill_manage`.
//!
//! A skill is a directory under `~/.axo/skills/<name>/` holding a `SKILL.md`
//! with YAML frontmatter (`name`, `description`) and optional reference files.
//! Listing renders the same `<available_skills>` block Hermes injects into the
//! volatile prompt tier, so the model sees an identical index.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::{arg_str, require_str, ToolError, ToolExecutor, ToolOutcome};

#[derive(Debug, Clone)]
pub struct Skill {
    pub name: String,
    pub description: String,
    pub category: Option<String>,
    pub dir: PathBuf,
}

impl ToolExecutor {
    fn skills_root(&self) -> PathBuf {
        self.home.join("skills")
    }

    /// Scans the skills tree: `skills/<name>` and `skills/<category>/<name>`.
    pub fn scan_skills(&self) -> Vec<Skill> {
        let root = self.skills_root();
        let mut found = Vec::new();
        let Ok(entries) = std::fs::read_dir(&root) else {
            return found;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if path.join("SKILL.md").is_file() {
                if let Some(skill) = read_skill(&path, None) {
                    found.push(skill);
                }
                continue;
            }
            if let Ok(nested) = std::fs::read_dir(&path) {
                let category = entry.file_name().to_string_lossy().to_string();
                for child in nested.flatten() {
                    if child.path().is_dir() {
                        if let Some(skill) = read_skill(&child.path(), Some(category.clone())) {
                            found.push(skill);
                        }
                    }
                }
            }
        }
        found.sort_by(|a, b| a.name.cmp(&b.name));
        found
    }

    /// The `<available_skills>` block for the prompt.
    pub fn skills_index(&self) -> Option<String> {
        let skills = self.scan_skills();
        if skills.is_empty() {
            return None;
        }
        let mut out = String::from("<available_skills>\n");
        for skill in skills {
            out.push_str(&format!("  <skill name=\"{}\">\n", skill.name));
            out.push_str(&format!(
                "    <description>{}</description>\n",
                skill.description
            ));
            out.push_str("    <location>local</location>\n  </skill>\n");
        }
        out.push_str("</available_skills>");
        Some(out)
    }

    pub(super) async fn skills_list(&self, args: &Value) -> ToolOutcome {
        let filter = arg_str(args, "category");
        let skills = self.scan_skills();
        let mut out = String::from("<available_skills>\n");
        let mut count = 0;
        for skill in skills {
            if let Some(category) = filter {
                if skill.category.as_deref() != Some(category) {
                    continue;
                }
            }
            count += 1;
            out.push_str(&format!("  <skill name=\"{}\">\n", skill.name));
            out.push_str(&format!(
                "    <description>{}</description>\n",
                skill.description
            ));
            if let Some(category) = skill.category.as_deref() {
                out.push_str(&format!("    <category>{category}</category>\n"));
            }
            out.push_str(&format!(
                "    <directory>{}</directory>\n  </skill>\n",
                skill.dir.display()
            ));
        }
        out.push_str("</available_skills>");
        if count == 0 {
            return Ok(match filter {
                Some(category) => {
                    format!("no skills in category '{category}' (add one with skill_manage)")
                }
                None => format!(
                    "no skills installed; create one with skill_manage action=create in {}",
                    self.skills_root().display()
                ),
            });
        }
        Ok(out)
    }

    pub(super) async fn skill_view(&self, args: &Value) -> ToolOutcome {
        let name = require_str(args, "name")?;
        let skill = self.find_skill(name)?;
        match arg_str(args, "file_path") {
            None => tokio::fs::read_to_string(skill.dir.join("SKILL.md"))
                .await
                .map_err(ToolError::Io),
            Some(relative) => {
                let target = safe_join(&skill.dir, relative)?;
                tokio::fs::read_to_string(&target)
                    .await
                    .map_err(|err| ToolError::Failed(format!("{}: {err}", target.display())))
            }
        }
    }

    pub(super) async fn skill_manage(&self, args: &Value) -> ToolOutcome {
        let operations = args
            .get("operations")
            .and_then(Value::as_array)
            .ok_or_else(|| ToolError::BadArguments("operations must be a list".into()))?;
        if operations.is_empty() {
            return Err(ToolError::BadArguments("operations is empty".into()));
        }
        let mut applied = Vec::new();
        for (index, operation) in operations.iter().enumerate() {
            let action = operation
                .get("action")
                .and_then(Value::as_str)
                .unwrap_or("");
            let name = operation
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim()
                .to_string();
            if name.is_empty() {
                return Err(ToolError::BadArguments(format!(
                    "operation {}: name is required",
                    index + 1
                )));
            }
            validate_name(&name)?;
            match action {
                "create" | "update" => {
                    let content = operation.get("content").and_then(Value::as_str).unwrap_or("");
                    if content.trim().is_empty() {
                        return Err(ToolError::BadArguments(format!(
                            "operation {}: content is required for {action}",
                            index + 1
                        )));
                    }
                    let category = operation.get("category").and_then(Value::as_str);
                    let dir = match category {
                        Some(category) if !category.trim().is_empty() => {
                            validate_name(category)?;
                            self.skills_root().join(category.trim())
                        }
                        _ => self.skills_root(),
                    }
                    .join(&name);
                    tokio::fs::create_dir_all(&dir).await?;
                    tokio::fs::write(dir.join("SKILL.md"), content).await?;
                    applied.push(format!("{action} {name} ({} chars)", content.chars().count()));
                }
                "patch" => {
                    let old = operation.get("old_string").and_then(Value::as_str).unwrap_or("");
                    let new = operation.get("new_string").and_then(Value::as_str).unwrap_or("");
                    if old.is_empty() {
                        return Err(ToolError::BadArguments(format!(
                            "operation {}: old_string is required for patch",
                            index + 1
                        )));
                    }
                    let skill = self.find_skill(&name)?;
                    let file = skill.dir.join("SKILL.md");
                    let text = tokio::fs::read_to_string(&file).await?;
                    let hits = text.matches(old).count();
                    if hits != 1 {
                        return Err(ToolError::Failed(format!(
                            "operation {}: old_string occurs {hits} times in {name}/SKILL.md",
                            index + 1
                        )));
                    }
                    tokio::fs::write(&file, text.replacen(old, new, 1)).await?;
                    applied.push(format!("patched {name}"));
                }
                "add_file" => {
                    let relative = operation
                        .get("file_path")
                        .and_then(Value::as_str)
                        .ok_or_else(|| ToolError::BadArguments(format!("operation {}: file_path is required", index + 1)))?;
                    let content = operation.get("content").and_then(Value::as_str).unwrap_or("");
                    let skill = self.find_skill(&name)?;
                    let target = safe_join(&skill.dir, relative)?;
                    if let Some(parent) = target.parent() {
                        tokio::fs::create_dir_all(parent).await?;
                    }
                    tokio::fs::write(&target, content).await?;
                    applied.push(format!("added {relative} to {name}"));
                }
                "delete" => {
                    let skill = self.find_skill(&name)?;
                    tokio::fs::remove_dir_all(&skill.dir).await?;
                    applied.push(format!("deleted {name}"));
                }
                other => {
                    return Err(ToolError::BadArguments(format!(
                        "operation {}: action must be create, update, patch, add_file or delete (got '{other}')",
                        index + 1
                    )))
                }
            }
        }
        Ok(format!(
            "{} operation(s): {}",
            applied.len(),
            applied.join("; ")
        ))
    }

    fn find_skill(&self, name: &str) -> Result<Skill, ToolError> {
        let wanted = name.rsplit(':').next().unwrap_or(name).trim();
        self.scan_skills()
            .into_iter()
            .find(|skill| skill.name == wanted)
            .ok_or_else(|| {
                ToolError::Failed(format!(
                    "no skill '{wanted}'; run skills_list to see what exists"
                ))
            })
    }
}

fn read_skill(dir: &Path, category: Option<String>) -> Option<Skill> {
    let text = std::fs::read_to_string(dir.join("SKILL.md")).ok()?;
    let name = frontmatter_value(&text, "name").unwrap_or_else(|| {
        dir.file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_default()
    });
    let description =
        frontmatter_value(&text, "description").unwrap_or_else(|| first_body_line(&text));
    Some(Skill {
        name,
        description,
        category,
        dir: dir.to_path_buf(),
    })
}

fn frontmatter_value(text: &str, key: &str) -> Option<String> {
    let mut in_frontmatter = false;
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed == "---" {
            if in_frontmatter {
                break;
            }
            in_frontmatter = true;
            continue;
        }
        if !in_frontmatter {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix(&format!("{key}:")) {
            return Some(rest.trim().trim_matches('"').trim_matches('\'').to_string());
        }
    }
    None
}

fn first_body_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|line| !line.is_empty() && !line.starts_with("---") && !line.starts_with('#'))
        .unwrap_or("")
        .to_string()
}

fn validate_name(name: &str) -> Result<(), ToolError> {
    let ok = !name.is_empty()
        && name.chars().count() <= 64
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
        && !name.starts_with('.');
    if ok {
        Ok(())
    } else {
        Err(ToolError::BadArguments(format!(
            "'{name}' is not a valid name: use lowercase letters, digits, - or _ (max 64)"
        )))
    }
}

fn safe_join(root: &Path, relative: &str) -> Result<PathBuf, ToolError> {
    let escapes = relative
        .split(['/', '\\'])
        .any(|part| part == ".." || part.starts_with('~'));
    let absolute = Path::new(relative).is_absolute();
    if escapes || absolute {
        return Err(ToolError::BadArguments(format!(
            "'{relative}' escapes the skill directory"
        )));
    }
    Ok(root.join(relative))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn executor(tag: &str) -> (ToolExecutor, PathBuf) {
        let dir = std::env::temp_dir().join(format!("axo-skills-{tag}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        (ToolExecutor::with_home(&dir, dir.join(".axo")), dir)
    }

    const SKILL: &str = "---\nname: pdf-edit\ndescription: Edit PDF text without breaking layout\n---\n\n# PDF edit\n\nSteps…\n";

    #[tokio::test]
    async fn create_list_view_patch_and_delete() {
        let (executor, dir) = executor("crud");
        let created = executor
            .execute(
                "skill_manage",
                &format!(
                    r#"{{"operations":[{{"action":"create","name":"pdf-edit","content":{}}}]}}"#,
                    serde_json::to_string(SKILL).unwrap()
                ),
            )
            .await;
        assert!(created.ok, "{}", created.content);

        let listed = executor.execute("skills_list", "{}").await;
        assert!(listed.content.contains("pdf-edit"));
        assert!(listed.content.contains("<available_skills>"));

        let viewed = executor
            .execute("skill_view", r#"{"name":"pdf-edit"}"#)
            .await;
        assert!(viewed.content.contains("# PDF edit"));

        let patched = executor
            .execute(
                "skill_manage",
                r#"{"operations":[{"action":"patch","name":"pdf-edit","old_string":"Steps…","new_string":"Steps 1–3."}]}"#,
            )
            .await;
        assert!(patched.ok, "{}", patched.content);

        let index = executor.skills_index().unwrap();
        assert!(index.contains("Edit PDF text without breaking layout"));

        let deleted = executor
            .execute(
                "skill_manage",
                r#"{"operations":[{"action":"delete","name":"pdf-edit"}]}"#,
            )
            .await;
        assert!(deleted.ok, "{}", deleted.content);
        assert!(executor.scan_skills().is_empty());
        std::fs::remove_dir_all(&dir).ok();
    }

    #[tokio::test]
    async fn categories_filter_the_listing() {
        let (executor, dir) = executor("category");
        executor
            .execute(
                "skill_manage",
                r#"{"operations":[{"action":"create","name":"deploy","category":"devops","content":"---\nname: deploy\ndescription: Ship it\n---\n"}]}"#,
            )
            .await;
        let filtered = executor
            .execute("skills_list", r#"{"category":"devops"}"#)
            .await;
        assert!(filtered.content.contains("deploy"));
        let other = executor
            .execute("skills_list", r#"{"category":"writing"}"#)
            .await;
        assert!(other.content.contains("no skills in category"));
        std::fs::remove_dir_all(&dir).ok();
    }

    #[test]
    fn names_cannot_escape_the_skills_directory() {
        assert!(validate_name("../etc").is_err());
        assert!(validate_name("ok-name_1").is_ok());
        let root = PathBuf::from("/tmp/skills/x");
        assert!(safe_join(&root, "../../etc/passwd").is_err());
        assert!(safe_join(&root, "references/a.md").is_ok());
    }
}
