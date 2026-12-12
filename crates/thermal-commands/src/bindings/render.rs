use std::borrow::Cow;
use std::collections::{BTreeMap, HashSet};

use specta::Types;
use specta::datatype::{DataType, Fields, NamedReferenceType, Reference};
use specta_typescript::{Exporter, FrameworkExporter, Typescript};

use super::CommandBindings;
use super::numbers::JsonNumbers;
use super::phases::{self, TypeKey, key};
use super::walk::walk;

enum Params {
    None,
    Inline(DataType),
    Named(DataType),
}

struct Command {
    name: String,
    params: Params,
    result: DataType,
    body: bool,
}

impl Command {
    fn options(&self) -> &'static str {
        if self.body {
            "InvokeOptions"
        } else {
            "CallOptions"
        }
    }
}

struct Event {
    name: &'static str,
    payload: DataType,
}

pub(super) fn render(
    bindings: &CommandBindings,
    package: &str,
    prelude: &str,
) -> Result<String, String> {
    let mut types = Types::default();
    let mut inputs = Vec::new();
    let mut outputs = Vec::new();
    for signature in bindings.commands.values() {
        inputs.push((signature.params)(&mut types));
        outputs.push((signature.result)(&mut types));
    }
    for payload in bindings.events.values() {
        outputs.push(payload(&mut types));
    }
    for definition in &bindings.types {
        outputs.push(definition(&mut types));
    }
    let mut types = phases::resolve(&types, &mut outputs, &mut inputs)?;

    let mut inlined = HashSet::new();
    let commands = bindings
        .commands
        .iter()
        .zip(inputs)
        .zip(&outputs)
        .map(|(((name, signature), params), result)| Command {
            name: name.clone(),
            params: params_of(params, &types, &mut inlined),
            result: result.clone(),
            body: signature.body,
        })
        .collect::<Vec<_>>();
    let events = bindings
        .events
        .keys()
        .zip(&outputs[commands.len()..])
        .map(|(name, payload)| Event {
            name,
            payload: payload.clone(),
        })
        .collect::<Vec<_>>();
    unique_keys(
        commands.iter().map(|command| command.name.as_str()),
        "command",
    )?;
    unique_keys(events.iter().map(|event| event.name), "event")?;

    let exported = &outputs[commands.len() + events.len()..];
    let referenced = referenced(&types, &commands, &events, exported);
    types.for_each_named_mut(|named| {
        if inlined.contains(&key(named)) && !referenced.contains(&key(named)) {
            named.ty = None;
        }
    });

    let package = package.to_owned();
    Exporter::from(Typescript::new())
        .framework_prelude(prelude.to_owned())
        .framework_runtime(move |exporter| {
            runtime(&exporter, &package, &commands, &events).map(Cow::Owned)
        })
        .export(&types, JsonNumbers)
        .map_err(|error| error.to_string())
}

fn params_of(dt: DataType, types: &Types, inlined: &mut HashSet<TypeKey>) -> Params {
    let named = match &dt {
        DataType::Reference(Reference::Named(reference)) => types
            .get(reference)
            .filter(|named| named.generics.is_empty()),
        _ => None,
    };
    let Some((named, ty)) = named.and_then(|named| Some((named, named.ty.clone()?))) else {
        return Params::Named(dt);
    };
    inlined.insert(key(named));
    match &ty {
        DataType::Struct(structure) if has_no_fields(&structure.fields) => Params::None,
        _ => Params::Inline(ty),
    }
}

fn has_no_fields(fields: &Fields) -> bool {
    match fields {
        Fields::Unit => true,
        Fields::Unnamed(_) => false,
        Fields::Named(fields) => fields.fields.is_empty(),
    }
}

fn referenced(
    types: &Types,
    commands: &[Command],
    events: &[Event],
    exported: &[DataType],
) -> HashSet<TypeKey> {
    let mut roots = types
        .iter_unsorted()
        .filter_map(|named| named.ty.clone())
        .collect::<Vec<_>>();
    for command in commands {
        roots.push(command.result.clone());
        if let Params::Inline(dt) | Params::Named(dt) = &command.params {
            roots.push(dt.clone());
        }
    }
    roots.extend(events.iter().map(|event| event.payload.clone()));
    roots.extend(exported.iter().cloned());

    let mut referenced = HashSet::new();
    for root in &mut roots {
        walk(root, &mut |dt| {
            if let DataType::Reference(Reference::Named(reference)) = dt
                && let NamedReferenceType::Reference { .. } = reference.inner
                && let Some(named) = types.get(reference)
            {
                referenced.insert(key(named));
            }
        });
    }
    referenced
}

fn runtime(
    exporter: &FrameworkExporter,
    package: &str,
    commands: &[Command],
    events: &[Event],
) -> Result<String, specta_typescript::Error> {
    let options = |body| commands.iter().any(|command| command.body == body);
    let imports = [
        (!commands.is_empty()).then_some("invoke"),
        (!events.is_empty()).then_some("listen"),
        options(false).then_some("type CallOptions"),
        options(true).then_some("type InvokeOptions"),
    ];
    let imports = imports.into_iter().flatten().collect::<Vec<_>>();
    if imports.is_empty() {
        return Ok(String::new());
    }
    let mut out = format!(
        "import {{ {} }} from {};\n",
        imports.join(", "),
        quoted(package)
    );

    if !commands.is_empty() {
        out.push_str("\nexport const commands = {\n");
        for command in commands {
            let name = quoted(&command.name);
            let result = exporter.reference(&command.result)?;
            let (params, value) = match &command.params {
                Params::None => (String::new(), "{}"),
                Params::Inline(dt) => (
                    format!("params: {}, ", exporter.inline(dt)?.replace('\n', "\n\t")),
                    "params",
                ),
                Params::Named(dt) => (format!("params: {}, ", exporter.reference(dt)?), "params"),
            };
            out.push_str(&format!(
                "\t{}: ({params}options?: {}) => invoke<{result}>({name}, {value}, options),\n",
                camel_case(&command.name),
                command.options(),
            ));
        }
        out.push_str("};\n");
    }

    if !events.is_empty() {
        out.push_str("\nexport const events = {\n");
        for event in events {
            let payload = exporter.reference(&event.payload)?;
            out.push_str(&format!(
                "\t{}: (callback: (payload: {payload}) => void) => listen<{payload}>({}, callback),\n",
                camel_case(event.name),
                quoted(event.name)
            ));
        }
        out.push_str("};\n");
    }
    Ok(out)
}

fn unique_keys<'a>(names: impl Iterator<Item = &'a str>, kind: &str) -> Result<(), String> {
    let mut keys = BTreeMap::new();
    for name in names {
        if let Some(other) = keys.insert(camel_case(name), name) {
            return Err(format!(
                "the {kind}s `{other}` and `{name}` both become `{}` in TypeScript",
                camel_case(name)
            ));
        }
    }
    Ok(())
}

fn camel_case(name: &str) -> String {
    name.split(|c: char| !c.is_ascii_alphanumeric())
        .filter(|part| !part.is_empty())
        .enumerate()
        .flat_map(|(index, part)| {
            let mut chars = part.chars();
            let first = chars.next().map(|first| match index {
                0 => first.to_ascii_lowercase(),
                _ => first.to_ascii_uppercase(),
            });
            first.into_iter().chain(chars)
        })
        .collect()
}

fn quoted(name: &str) -> String {
    serde_json::Value::from(name).to_string()
}

#[cfg(test)]
mod tests {
    use crate::{CommandBindings, WithBody};

    #[test]
    fn commands_that_read_bytes_take_a_body() {
        let mut bindings = CommandBindings::default();
        bindings.command::<WithBody<String>, ()>("file.save");
        bindings.command::<String, ()>("file.open");
        let rendered = bindings
            .render("@app/commands", "// Generated")
            .expect("bindings render");
        assert!(rendered.contains("import { invoke, type CallOptions, type InvokeOptions }"));
        assert!(rendered.contains("fileSave: (params: string, options?: InvokeOptions)"));
        assert!(rendered.contains("fileOpen: (params: string, options?: CallOptions)"));
    }
}
