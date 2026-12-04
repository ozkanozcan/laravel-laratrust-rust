//! What a route requires, parsed from the PHP package's middleware parameter strings.
//!
//! Commas separate the parameters and pipes separate the values within one, like in `role:admin|editor`. After the
//! names come an optional team and the options: `require_all` and `guard:{name}|{name}`. For example:
//!
//! - `admin|editor,my-team,require_all,guard:web|admin`
//! - `posts.edit,guard:web|admin`
//!
//! The 8.x forms (`require_all|guard:web|guard:admin`) work too.

use crate::error::{Error, Result};
use crate::laratrust::UserHandle;
use crate::names::Names;
use crate::store::Store;
use crate::types::Ref;

/// The team and the options that follow the names in a middleware parameter list.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Options {
    /// The team, as written (a key or a name).
    pub team: Option<String>,
    /// Whether every name is required.
    pub require_all: bool,
    /// The guards that were named. Laravel Rust resolves the user through the guard of its user type, so the
    /// integration does not use them; they are kept so strings written for the PHP package still parse.
    pub guards: Vec<String>,
}

impl Options {
    /// Parse the parameters after the names (each may hold several values separated by `|`).
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParameter`] when a parameter does not fit, so a mistyped team is never ignored.
    pub fn parse<'a>(parameters: impl IntoIterator<Item = &'a str>) -> Result<Self> {
        let mut options = Self::default();
        let mut in_options = false;
        let mut in_guards = false;

        for parameter in parameters {
            for option in parameter.split('|') {
                if option.is_empty() {
                    continue;
                }

                if option == "require_all" {
                    options.require_all = true;
                    in_options = true;
                    in_guards = false;
                } else if let Some(guard) = option.strip_prefix("guard:") {
                    options.guards.push(guard.to_owned());
                    in_options = true;
                    in_guards = true;
                } else if in_guards {
                    options.guards.push(option.to_owned());
                } else if !in_options && options.team.is_none() {
                    options.team = Some(option.to_owned());
                } else {
                    return Err(Error::InvalidParameter(option.to_owned()));
                }
            }
        }

        Ok(options)
    }

    /// The team as a reference.
    #[must_use]
    pub fn team_ref(&self) -> Option<Ref> {
        self.team.as_deref().map(Ref::from)
    }

    /// Build the `team,options` tail of a parameter string.
    fn tail(&self) -> Vec<String> {
        let mut parts = Vec::new();

        if let Some(team) = &self.team {
            parts.push(team.clone());
        }

        let mut options = Vec::new();

        if self.require_all {
            options.push("require_all".to_owned());
        }

        if !self.guards.is_empty() {
            options.push(format!("guard:{}", self.guards.join("|")));
        }

        if !options.is_empty() {
            parts.push(options.join(","));
        }

        parts
    }
}

/// What a request must have to pass: roles, permissions, or the `ability` combination.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Requirement {
    /// The `role` middleware.
    Roles {
        /// The role names.
        names: Names,
        /// The team and options.
        options: Options,
    },
    /// The `permission` middleware.
    Permissions {
        /// The permission names.
        names: Names,
        /// The team and options.
        options: Options,
    },
    /// The `ability` middleware: roles and permissions together.
    Ability {
        /// The role names.
        roles: Names,
        /// The permission names.
        permissions: Names,
        /// The team and options (`require_all` is `validate_all`).
        options: Options,
    },
}

impl Requirement {
    /// A role requirement from the parameter string after `role:`, such as `admin|editor,my-team,require_all`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParameter`] for a parameter that does not fit.
    pub fn roles(spec: &str) -> Result<Self> {
        let (names, options) = split(spec)?;

        Ok(Self::Roles { names, options })
    }

    /// A permission requirement from the parameter string after `permission:`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParameter`] for a parameter that does not fit.
    pub fn permissions(spec: &str) -> Result<Self> {
        let (names, options) = split(spec)?;

        Ok(Self::Permissions { names, options })
    }

    /// An ability requirement from the parameter string after `ability:`, such as `admin|owner,posts.edit,my-team`.
    ///
    /// # Errors
    ///
    /// [`Error::InvalidParameter`] for a parameter that does not fit or a missing permissions list.
    pub fn ability(spec: &str) -> Result<Self> {
        let mut parts = spec.split(',');
        let roles = Names::from(parts.next().unwrap_or_default());
        let permissions = parts
            .next()
            .map(Names::from)
            .ok_or_else(|| Error::InvalidParameter("the ability middleware needs roles and permissions".into()))?;
        let options = Options::parse(parts)?;

        Ok(Self::Ability {
            roles,
            permissions,
            options,
        })
    }

    /// Scope the requirement to a team (a key or a name).
    #[must_use]
    pub fn with_team(mut self, team: impl ToString) -> Self {
        self.options_mut().team = Some(team.to_string());
        self
    }

    /// Require every name instead of one (`validate_all` for an ability).
    #[must_use]
    pub fn with_require_all(mut self) -> Self {
        self.options_mut().require_all = true;
        self
    }

    fn options_mut(&mut self) -> &mut Options {
        match self {
            Self::Roles { options, .. } | Self::Permissions { options, .. } | Self::Ability { options, .. } => options,
        }
    }

    /// The parameter string, like the PHP package's `using()` helpers build it.
    #[must_use]
    pub fn to_parameters(&self) -> String {
        let (mut parts, options) = match self {
            Self::Roles { names, options } | Self::Permissions { names, options } => {
                (vec![names.as_slice().join("|")], options)
            }
            Self::Ability {
                roles,
                permissions,
                options,
            } => (
                vec![roles.as_slice().join("|"), permissions.as_slice().join("|")],
                options,
            ),
        };

        parts.extend(options.tail());

        parts.join(",")
    }

    /// Whether the user passes.
    ///
    /// # Errors
    ///
    /// Storage errors.
    pub async fn passes<S: Store>(&self, user: &UserHandle<'_, S>) -> Result<bool> {
        let (options, kind) = match self {
            Self::Roles { options, .. } | Self::Permissions { options, .. } | Self::Ability { options, .. } => {
                (options, self)
            }
        };
        let user = match options.team_ref() {
            Some(team) => user.in_team(team),
            None => user.clone(),
        };

        match kind {
            Self::Roles { names, .. } => user.has_roles(names.clone(), options.require_all).await,
            Self::Permissions { names, .. } => user.has_permissions(names.clone(), options.require_all).await,
            Self::Ability { roles, permissions, .. } => {
                user.ability_with(roles.clone(), permissions.clone(), options.require_all)
                    .await
            }
        }
    }
}

fn split(spec: &str) -> Result<(Names, Options)> {
    let mut parts = spec.split(',');
    let names = Names::from(parts.next().unwrap_or_default());

    Ok((names, Options::parse(parts)?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_team_and_options() {
        let requirement = Requirement::roles("admin|editor,my-team,require_all,guard:web|admin").unwrap();
        let Requirement::Roles { names, options } = &requirement else {
            panic!("not a role requirement");
        };

        assert_eq!(names.as_slice(), ["admin", "editor"]);
        assert_eq!(options.team.as_deref(), Some("my-team"));
        assert!(options.require_all);
        assert_eq!(options.guards, ["web", "admin"]);
        assert_eq!(
            requirement.to_parameters(),
            "admin|editor,my-team,require_all,guard:web|admin"
        );
    }

    #[test]
    fn the_eight_x_form_works() {
        let options = Options::parse(["require_all|guard:web|api"]).unwrap();

        assert!(options.require_all);
        assert_eq!(options.guards, ["web", "api"]);
        assert_eq!(options.team, None);
    }

    #[test]
    fn a_team_after_the_options_is_an_error() {
        assert!(matches!(
            Requirement::permissions("posts.edit,require_all,my-team"),
            Err(Error::InvalidParameter(option)) if option == "my-team"
        ));
        assert!(Requirement::permissions("posts.edit,a,b").is_err());
    }

    #[test]
    fn an_ability_needs_both_lists() {
        assert!(Requirement::ability("admin").is_err());

        let requirement = Requirement::ability("admin|owner,posts.edit,team-1").unwrap();

        assert_eq!(requirement.to_parameters(), "admin|owner,posts.edit,team-1");
    }
}
