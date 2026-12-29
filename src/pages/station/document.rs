use super::*;

fn value_view(theme: sapid::Theme, value: Value) -> View {
    let mut value = Some(value);
    Box::new(widget(move |scope| {
        match value.take().ok_or(glory::ui::Error::Gone)? {
            Value::Object(fields) => {
                let mut simple = Vec::new();
                let mut nested = Vec::new();
                for (key, value) in fields {
                    if value.is_object() || value.is_array() {
                        nested.push((key, value));
                    } else {
                        simple.push((key.replace('_', " "), scalar(&value)));
                    }
                }
                ui::details(simple).show_in(scope)?;
                for (key, value) in nested {
                    ui::heading(key.replace('_', " ")).show_in(scope)?;
                    value_view(theme.clone(), value).show_in(scope)?;
                }
            }
            Value::Array(values) if values.is_empty() => {
                text().content(t("common.no_results")).show_in(scope)?;
            }
            Value::Array(values) => {
                let (headers, rows) = tabular(&values);
                ui::table(theme.clone(), headers, rows).show_in(scope)?;
            }
            value => text().content(scalar(&value)).show_in(scope)?,
        }
        Ok(())
    }))
}
fn readable(value: &Value) -> String {
    match value {
        Value::Object(fields) => fields
            .iter()
            .map(|(key, value)| format!("{}: {}", key.replace('_', " "), readable(value)))
            .collect::<Vec<_>>()
            .join("; "),
        Value::Array(values) => values.iter().map(readable).collect::<Vec<_>>().join("; "),
        value => scalar(value),
    }
}
fn tabular(values: &[Value]) -> (Vec<String>, Vec<Vec<String>>) {
    let keys: Vec<_> = values
        .iter()
        .filter_map(Value::as_object)
        .flat_map(|row| row.keys().cloned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    if keys.is_empty() {
        return (
            vec!["Value".to_owned()],
            values.iter().map(|value| vec![readable(value)]).collect(),
        );
    }
    let headers = keys.iter().map(|key| key.replace('_', " ")).collect();
    let rows = values
        .iter()
        .map(|row| {
            keys.iter()
                .map(|key| row.get(key).map(readable).unwrap_or_else(|| "—".into()))
                .collect()
        })
        .collect();
    (headers, rows)
}
pub(super) fn export_section(name: &str, section: Value) {
    match section {
        Value::Array(rows) => {
            let (headers, rows) = tabular(&rows);
            let borrowed = headers.iter().map(String::as_str).collect::<Vec<_>>();
            let csv = crate::utils::fmt::csv::build_csv(&borrowed, &rows);
            crate::utils::fmt::csv::export_to_csv(&format!("{}.csv", name.replace(' ', "-")), &csv);
        }
        Value::Object(fields) => {
            for (field, value) in fields {
                if value.is_array() {
                    export_section(&format!("{name}-{field}"), value);
                }
            }
        }
        _ => {}
    }
}
fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "—".into(),
        Value::String(value) => value.clone(),
        value => value.to_string(),
    }
}

pub fn render(theme: sapid::Theme, document: Document) -> View {
    if let Some(render) = document.view.as_ref() {
        let render = render.clone();
        return Box::new(widget(move |scope| {
            render(scope, theme.clone()).show_in(scope)
        }));
    }
    let mut document = Some(document);
    Box::new(widget(move |scope| {
        let document = document.take().ok_or(glory::ui::Error::Gone)?;
        for (title, value) in document.sections {
            let value = value().unwrap_or_else(|e| Value::String(e.message));
            sapid::card()
                .theme(theme.clone())
                .title(title)
                .fill(value_view(theme.clone(), value))
                .show_in(scope)?;
        }
        Ok(())
    }))
}
