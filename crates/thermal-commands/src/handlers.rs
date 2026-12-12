use std::{collections::BTreeMap, future::Future, pin::Pin, sync::Arc};

use super::command::{CommandError, CommandRequest, CommandResult};

/// The answer of an async handler, which the bridge awaits without holding a
/// worker thread.
pub type CommandFuture = Pin<Box<dyn Future<Output = CommandResult> + Send>>;

/// What a dispatched command produced: its answer, or a future that answers it.
pub enum CommandOutcome {
    Ready(CommandResult),
    Pending(CommandFuture),
}

#[derive(Clone)]
enum BridgeHandler {
    Sync(Arc<dyn Fn(CommandRequest) -> CommandResult + Send + Sync>),
    Async(Arc<dyn Fn(CommandRequest) -> CommandFuture + Send + Sync>),
}

#[derive(Clone, Default)]
pub struct CommandHandlers {
    handlers: BTreeMap<String, BridgeHandler>,
}

impl std::fmt::Debug for CommandHandlers {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CommandHandlers")
            .field("commands", &self.handlers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl CommandHandlers {
    pub fn register<F>(&mut self, command_name: impl Into<String>, handler: F)
    where
        F: Fn(CommandRequest) -> CommandResult + Send + Sync + 'static,
    {
        self.handlers
            .insert(command_name.into(), BridgeHandler::Sync(Arc::new(handler)));
    }

    pub fn register_async<F, Fut>(&mut self, command_name: impl Into<String>, handler: F)
    where
        F: Fn(CommandRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = CommandResult> + Send + 'static,
    {
        self.handlers.insert(
            command_name.into(),
            BridgeHandler::Async(Arc::new(move |command| Box::pin(handler(command)))),
        );
    }

    /// Adds the handlers of `other`, which replace any registered here under
    /// the same name.
    pub fn extend(&mut self, other: CommandHandlers) {
        self.handlers.extend(other.handlers);
    }

    pub fn dispatch(&self, command: CommandRequest) -> CommandOutcome {
        match self.handlers.get(&command.name) {
            Some(BridgeHandler::Sync(handler)) => CommandOutcome::Ready(handler(command)),
            Some(BridgeHandler::Async(handler)) => CommandOutcome::Pending(handler(command)),
            None => CommandOutcome::Ready(Err(CommandError::new(format!(
                "Bridge command `{}` has no handler",
                command.name
            )))),
        }
    }
}
