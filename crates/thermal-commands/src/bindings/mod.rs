mod event;
mod numbers;
mod phases;
mod render;
mod request;
mod walk;

use std::collections::BTreeMap;

use specta::datatype::DataType;
use specta::{Type, Types};

pub use event::{AppEvent, Bytes};
pub use request::{TypedRequest, WithBody};

type Definition = fn(&mut Types) -> DataType;

#[derive(Clone, Copy, Debug)]
struct CommandSignature {
    params: Definition,
    result: Definition,
    body: bool,
}

/// The typed commands and events an app's interface can use, rendered as the
/// TypeScript module it imports to call them.
#[derive(Clone, Debug, Default)]
pub struct CommandBindings {
    commands: BTreeMap<String, CommandSignature>,
    events: BTreeMap<&'static str, Definition>,
    types: Vec<Definition>,
}

impl CommandBindings {
    pub fn command<Req: TypedRequest, Res: Type>(&mut self, name: impl Into<String>) {
        self.commands.insert(
            name.into(),
            CommandSignature {
                params: Req::params_definition,
                result: Res::definition,
                body: Req::BODY,
            },
        );
    }

    pub fn event<T: Type>(&mut self, event: &AppEvent<T>) {
        self.events.insert(event.name(), T::definition);
    }

    /// Adds a type pages use without a command or event naming it, such as
    /// one a shared package passes around.
    pub fn export<T: Type>(&mut self) {
        self.types.push(T::definition);
    }

    /// Renders the bindings as a TypeScript module that imports `invoke` and
    /// `listen` from `package` and opens with the `prelude` comment.
    pub fn render(&self, package: &str, prelude: &str) -> Result<String, String> {
        render::render(self, package, prelude)
    }
}
