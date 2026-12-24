//! Model effort is a choice in the project policy. New levels need explicit approval.
use anyhow::{Result, ensure};

use super::Policy;
use crate::gate::Effort;

pub(super) fn defaults() -> Vec<Effort> {
    vec![Effort::High]
}

pub(super) fn validate(levels: &[Effort]) -> Result<()> {
    ensure!(!levels.is_empty(), "list at least one level in `efforts`");
    for (index, level) in levels.iter().enumerate() {
        ensure!(
            !levels.iter().take(index).any(|previous| previous == level),
            "duplicate level in `efforts`"
        );
    }
    Ok(())
}

impl Effort {
    pub fn name(self) -> &'static str {
        match self {
            Self::Low => "low",
            Self::Medium => "medium",
            Self::High => "high",
        }
    }
}

impl Policy {
    pub fn effort_names(&self) -> String {
        self.efforts
            .iter()
            .map(|level| level.name())
            .collect::<Vec<_>>()
            .join(", ")
    }

    pub fn check_effort(&self, effort: Effort) -> Result<()> {
        ensure!(
            self.efforts.contains(&effort),
            "this project does not accept {} effort, allowed levels are {}",
            effort.name(),
            self.effort_names()
        );
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::policy::tests::policy;

    #[test]
    fn effort_is_an_explicit_list() {
        let mut rules = policy();
        assert_eq!(rules.efforts, [Effort::High]);
        assert!(rules.check_effort(Effort::High).is_ok());
        for level in [Effort::Low, Effort::Medium] {
            assert!(rules.check_effort(level).is_err());
        }
        rules.efforts = vec![Effort::Low, Effort::High];
        rules.validate().unwrap();
        assert!(rules.check_effort(Effort::Low).is_ok());
        assert!(rules.check_effort(Effort::Medium).is_err());
        rules.efforts.push(Effort::High);
        assert!(rules.validate().is_err());
        rules.efforts.clear();
        assert!(rules.validate().is_err());
        let text = toml::to_string(&rules)
            .unwrap()
            .replace("efforts = []", "efforts = [\"other\"]");
        assert!(toml::from_str::<Policy>(&text).is_err());
    }
}
