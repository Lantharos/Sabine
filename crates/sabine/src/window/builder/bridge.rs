use std::future::Future;

use sabine_bridge::BridgeCommandDescriptor;
use specta::Type;
use thermal_commands::{
    AppEvent, CommandError, CommandRequest, CommandResponse, CommandResult, TypedRequest,
};

use crate::SabineWindow;

impl SabineWindow {
    /// Registers a command the window's pages can call. The handler runs on
    /// one of the bridge's worker threads, so it should not wait on slow work;
    /// use [`Self::bridge_handler_async`] for that.
    pub fn bridge_handler<F>(self, command_name: impl Into<String>, handler: F) -> Self
    where
        F: Fn(CommandRequest) -> CommandResult + Send + Sync + 'static,
    {
        self.bridge_descriptor_handler(BridgeCommandDescriptor::new(command_name), handler)
    }

    /// Registers a command that deserializes params into `Req` and
    /// serializes the handler return value as JSON. The command is part of
    /// the app's TypeScript bindings. A [`WithBody`](crate::WithBody) `Req`
    /// also receives the bytes the page sends with the call.
    pub fn bridge_typed<Req, Res, F>(mut self, command_name: impl Into<String>, handler: F) -> Self
    where
        Req: TypedRequest,
        Res: serde::Serialize + Type,
        F: Fn(Req) -> Result<Res, CommandError> + Send + Sync + 'static,
    {
        let command_name = command_name.into();
        self.bridge_bindings
            .command::<Req, Res>(command_name.clone());
        self.bridge_handler(command_name, move |command| {
            json_response(handler(Req::from_command(command)?)?)
        })
    }

    /// Registers an async command that deserializes params into `Req` and
    /// serializes the handler's answer as JSON. It is awaited like
    /// [`Self::bridge_handler_async`].
    pub fn bridge_typed_async<Req, Res, F, Fut>(
        mut self,
        command_name: impl Into<String>,
        handler: F,
    ) -> Self
    where
        Req: TypedRequest,
        Res: serde::Serialize + Type,
        F: Fn(Req) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = Result<Res, CommandError>> + Send + 'static,
    {
        let command_name = command_name.into();
        self.bridge_bindings
            .command::<Req, Res>(command_name.clone());
        self.bridge_handler_async(command_name, move |command| {
            let answer = Req::from_command(command).map(&handler);
            async move { json_response(answer?.await?) }
        })
    }

    /// Adds an event the app sends with
    /// [`BridgeEventEmitter::send`](crate::BridgeEventEmitter::send) to the
    /// app's TypeScript bindings.
    pub fn bridge_event<T: Type>(mut self, event: &AppEvent<T>) -> Self {
        self.bridge_bindings.event(event);
        self
    }

    /// Adds a type to the app's TypeScript bindings that no command or event
    /// names, such as one a shared page package uses.
    pub fn bridge_type<T: Type>(mut self) -> Self {
        self.bridge_bindings.export::<T>();
        self
    }

    /// Registers a command that the descriptor's extra origins may also call.
    pub fn bridge_descriptor_handler<F>(
        mut self,
        descriptor: BridgeCommandDescriptor,
        handler: F,
    ) -> Self
    where
        F: Fn(CommandRequest) -> CommandResult + Send + Sync + 'static,
    {
        self.bridge_handlers
            .register(descriptor.name.clone(), handler);
        self.config.bridge.register_descriptor(descriptor);
        self
    }

    /// Registers a command whose handler is awaited on the bridge's async
    /// runtime, so waiting on I/O or timers holds no thread. The runtime is
    /// Tokio, so Tokio timers and I/O work inside the handler.
    pub fn bridge_handler_async<F, Fut>(self, command_name: impl Into<String>, handler: F) -> Self
    where
        F: Fn(CommandRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = CommandResult> + Send + 'static,
    {
        self.bridge_descriptor_handler_async(BridgeCommandDescriptor::new(command_name), handler)
    }

    pub fn bridge_descriptor_handler_async<F, Fut>(
        mut self,
        descriptor: BridgeCommandDescriptor,
        handler: F,
    ) -> Self
    where
        F: Fn(CommandRequest) -> Fut + Send + Sync + 'static,
        Fut: Future<Output = CommandResult> + Send + 'static,
    {
        self.bridge_handlers
            .register_async(descriptor.name.clone(), handler);
        self.config.bridge.register_descriptor(descriptor);
        self
    }
}

fn json_response(answer: impl serde::Serialize) -> CommandResult {
    let value = serde_json::to_value(answer)
        .map_err(|error| CommandError::new(format!("failed to encode bridge result: {error}")))?;
    Ok(CommandResponse::json(value))
}
