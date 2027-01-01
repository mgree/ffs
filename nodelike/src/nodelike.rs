use std::borrow::Cow;
use std::io;
use std::str::FromStr;

use base64::display::Base64Display;
use base64::engine::general_purpose::{GeneralPurpose, STANDARD};
use tracing::debug;

use super::config::Config;

use ::toml as serde_toml;

#[macro_export]
macro_rules! time_ns {
    ($msg:expr, $e:expr, $timing:expr) => {{
        let start = std::time::Instant::now();
        let v = $e;

        let msg = $msg;
        let elapsed = start.elapsed().as_nanos();
        if $timing {
            eprintln!("{msg},{elapsed}");
        } else {
            tracing::info!("{msg} ({elapsed}ns)");
        }
        v
    }};
}

/// The possible formats.
///
/// When extending, don't forget to also extend `cli::POSSIBLE_FORMATS`.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Format {
    Json,
    Toml,
    Yaml,
}

/// Types classifying string data.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Typ {
    Auto,
    Null,
    Boolean,
    Integer,
    Float,
    Datetime,
    String,
    Bytes,
}

impl std::fmt::Display for Format {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        write!(
            f,
            "{}",
            match self {
                Format::Json => "json",
                Format::Toml => "toml",
                Format::Yaml => "yaml",
            }
        )
    }
}

impl std::fmt::Display for Typ {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> Result<(), std::fmt::Error> {
        write!(
            f,
            "{}",
            match self {
                Typ::Auto => "auto",
                Typ::Null => "null",
                Typ::Boolean => "boolean",
                Typ::Bytes => "bytes",
                Typ::Datetime => "datetime",
                Typ::Float => "float",
                Typ::Integer => "integer",
                Typ::String => "string",
            }
        )
    }
}

#[derive(Debug)]
pub enum ParseFormatError {
    NoSuchFormat(String),
    NoFormatProvided,
}

impl FromStr for Format {
    type Err = ParseFormatError;

    fn from_str(s: &str) -> Result<Self, ParseFormatError> {
        let s = s.trim().to_lowercase();

        if s == "json" {
            Ok(Format::Json)
        } else if s == "toml" {
            Ok(Format::Toml)
        } else if s == "yaml" || s == "yml" {
            Ok(Format::Yaml)
        } else {
            Err(ParseFormatError::NoSuchFormat(s))
        }
    }
}

impl FromStr for Typ {
    type Err = ();

    fn from_str(s: &str) -> Result<Self, ()> {
        let s = s.trim().to_lowercase();

        if s == "auto" {
            Ok(Typ::Auto)
        } else if s == "null" {
            Ok(Typ::Null)
        } else if s == "boolean" || s == "bool" {
            Ok(Typ::Boolean)
        } else if s == "bytes" {
            Ok(Typ::Bytes)
        } else if s == "datetime" || s == "date" || s == "time" {
            Ok(Typ::Datetime)
        } else if s == "float" || s == "double" || s == "real" {
            Ok(Typ::Float)
        } else if s == "integer" || s == "int" {
            Ok(Typ::Integer)
        } else if s == "string" {
            Ok(Typ::String)
        } else {
            Err(())
        }
    }
}

impl Format {
    pub fn can_be_pretty(&self) -> bool {
        match self {
            Format::Json | Format::Toml => true,
            Format::Yaml => false,
        }
    }
}

/// The ffs data model; it represents just one layer---lists and maps are
/// parameterized over the underlying value type V. (Strings are too, so that
/// they can be borrowed.)
pub enum Node<V, S = String> {
    String(Typ, S),
    Bytes(Vec<u8>),

    List(Vec<V>),
    /// We use a `Vec` rather than a `Map` or `HashMap` to ensure we preserve
    /// whatever order during renaming.
    ///
    /// It's a little bit annoying that, e.g., serde_json and toml use different
    /// maps internally. :(
    Map(Vec<(String, V)>),
}

/// Something that can be written out as a value of type `V`, without having to
/// build the whole value first; see `Nodelike::write_tree`.
///
/// Each `T` is a handle on one node (say, an inode number or a path).
pub trait Tree<V: Nodelike>: Sized {
    fn layer(&self) -> io::Result<Layer<'_, V, Self>>;

    /// Would `layer` give us a map? (This should be cheaper to work out.)
    fn is_map(&self) -> bool;
}

/// The outermost layer of a `Tree`.
pub enum Layer<'a, V: Nodelike, T> {
    /// An existing value, which could be anything.
    Value(V::Ref<'a>),
    /// A value made for the occasion, which shouldn't have children.
    Leaf(V),
    /// Binary data, which gets written as a base64 string.
    Bytes(Cow<'a, [u8]>),
    List(Vec<T>),
    /// Written in order; the names should be unique.
    Map(Vec<(String, T)>),
}

/// Encodes as it's displayed. There's nothing in base64 to escape, so you can put
/// quotes around it in any format.
fn base64(bytes: &[u8]) -> Base64Display<'_, 'static, GeneralPurpose> {
    Base64Display::new(bytes, &STANDARD)
}

/// Values that can be converted to a `Node`, which can be in turn processed by
/// the worklist algorithm
pub trait Nodelike
where
    Self: std::fmt::Debug + std::fmt::Display + Sync + Send + 'static,
{
    /// Number of "nodes" in the given value. This should correspond to the
    /// number of inodes needed to accommodate the value.
    fn size(&self) -> usize;

    /// Predicts filetypes (directory vs. regular file) for values.
    ///
    /// Since FUSE filesystems need to have directories at the root, it's
    /// important that only compound values be converted to fileysstems, i.e.,
    /// values which yield `true`.
    fn is_dir(&self) -> bool;

    /// Characterizes the outermost value. Drives the worklist algorithm.
    fn node(self, config: &Config) -> Node<Self>
    where
        Self: Sized;

    /// A borrowed value, so that we can look inside without copying.
    type Ref<'a>: Copy
    where
        Self: Sized;

    fn as_ref(&self) -> Self::Ref<'_>
    where
        Self: Sized;

    /// Just like `node`, but borrowing the children and strings.
    ///
    /// Strings don't get a newline at the end, since saving would remove it.
    fn node_ref<'a>(value: Self::Ref<'a>, config: &Config) -> Node<Self::Ref<'a>, Cow<'a, str>>
    where
        Self: Sized;

    /// Would `node_ref` give us a map?
    fn is_map(value: Self::Ref<'_>) -> bool
    where
        Self: Sized;

    /// Converts from a string.
    ///
    /// Should never be called when `typ == Typ::Bytes`.
    fn from_string(typ: Typ, v: String, config: &Config) -> Self
    where
        Self: Sized;

    /// Loading
    fn from_reader(reader: impl io::Read) -> io::Result<Self>
    where
        Self: Sized;

    /// Saving, with optional pretty printing. We write a `Tree` so that you don't
    /// need to build the whole value first.
    fn write_tree<T: Tree<Self>>(
        tree: &T,
        writer: &mut dyn io::Write,
        config: &Config,
    ) -> io::Result<()>
    where
        Self: Sized;
}

////////////////////////////////////////////////////////////////////////////////
/// JSON Nodelike implementation
pub mod json {
    use super::*;
    use serde::ser::{Error, Serialize, Serializer};
    pub use serde_json::Value;

    struct SerializeTree<'a, T>(&'a T);

    impl<T: Tree<Value>> Serialize for SerializeTree<'_, T> {
        fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            match self.0.layer().map_err(S::Error::custom)? {
                Layer::Value(v) => v.serialize(serializer),
                Layer::Leaf(v) => v.serialize(serializer),
                Layer::Bytes(bytes) => serializer.collect_str(&base64(&bytes)),
                Layer::List(ts) => serializer.collect_seq(ts.iter().map(SerializeTree)),
                Layer::Map(fts) => {
                    serializer.collect_map(fts.iter().map(|(f, t)| (f, SerializeTree(t))))
                }
            }
        }
    }

    impl Nodelike for Value {
        /// `Value::Object` and `Value::Array` map to directories; everything else is a
        /// regular file.
        fn is_dir(&self) -> bool {
            match self {
                Value::Object(_) | Value::Array(_) => true,
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => false,
            }
        }

        fn size(&self) -> usize {
            match self {
                Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => 1,
                Value::Array(vs) => vs.iter().map(|v| v.size()).sum::<usize>() + 1,
                Value::Object(fvs) => fvs.iter().map(|(_, v)| v.size()).sum::<usize>() + 1,
            }
        }

        fn node(self, config: &Config) -> Node<Self> {
            let nl = if config.add_newlines { "\n" } else { "" };

            match self {
                Value::Null => Node::String(Typ::Null, "".into()), // always empty
                Value::Bool(b) => Node::String(Typ::Boolean, format!("{b}{nl}")),
                Value::Number(n) => Node::String(Typ::Float, format!("{n}{nl}")),
                Value::String(s) => {
                    Node::String(Typ::String, if s.ends_with('\n') { s } else { s + nl })
                }
                Value::Array(vs) => Node::List(vs),
                Value::Object(fvs) => Node::Map(fvs.into_iter().collect()),
            }
        }

        type Ref<'a> = &'a Value;

        fn as_ref(&self) -> &Value {
            self
        }

        fn node_ref<'a>(
            value: Self::Ref<'a>,
            config: &Config,
        ) -> Node<Self::Ref<'a>, Cow<'a, str>> {
            match value {
                Value::Array(vs) => Node::List(vs.iter().collect()),
                Value::Object(fvs) => Node::Map(fvs.iter().map(|(f, v)| (f.clone(), v)).collect()),
                Value::String(s) => Node::String(Typ::String, s.into()),
                // numbers, booleans, and nulls are cheap to copy
                leaf => match leaf.clone().node(config) {
                    Node::String(typ, s) => Node::String(typ, s.into()),
                    Node::Bytes(_) | Node::List(_) | Node::Map(_) => {
                        unreachable!("only strings are left")
                    }
                },
            }
        }

        fn is_map(value: Self::Ref<'_>) -> bool {
            value.is_object()
        }

        fn from_string(typ: Typ, contents: String, _config: &Config) -> Self {
            match typ {
                Typ::Auto => {
                    if contents.is_empty() {
                        Value::Null
                    } else if contents == "true" {
                        Value::Bool(true)
                    } else if contents == "false" {
                        Value::Bool(false)
                    } else if let Ok(n) = serde_json::Number::from_str(&contents) {
                        Value::Number(n)
                    } else {
                        Value::String(contents)
                    }
                }
                Typ::Boolean => {
                    if contents == "true" {
                        Value::Bool(true)
                    } else if contents == "false" {
                        Value::Bool(false)
                    } else {
                        debug!("string '{contents}' tagged as boolean");
                        Value::String(contents)
                    }
                }
                Typ::Bytes => panic!("from_string called at typ::bytes"),
                Typ::Datetime => Value::String(contents),
                Typ::Float => {
                    if let Ok(n) = serde_json::Number::from_str(&contents) {
                        Value::Number(n)
                    } else {
                        debug!("string '{contents}' tagged as float");
                        Value::String(contents)
                    }
                }
                Typ::Integer => {
                    if let Ok(n) = serde_json::Number::from_str(&contents) {
                        Value::Number(n)
                    } else {
                        debug!("string '{contents}' tagged as float");
                        Value::String(contents)
                    }
                }
                Typ::Null => {
                    if contents.is_empty() {
                        Value::Null
                    } else {
                        debug!("string '{contents}' tagged as null");
                        Value::String(contents)
                    }
                }
                Typ::String => Value::String(contents),
            }
        }

        fn write_tree<T: Tree<Self>>(
            tree: &T,
            writer: &mut dyn io::Write,
            config: &Config,
        ) -> io::Result<()> {
            if config.pretty {
                serde_json::to_writer_pretty(writer, &SerializeTree(tree))?;
            } else {
                serde_json::to_writer(writer, &SerializeTree(tree))?;
            }
            Ok(())
        }

        fn from_reader(reader: impl io::Read) -> io::Result<Self> {
            // serde_json reads a byte at a time
            Ok(serde_json::from_reader(io::BufReader::new(reader))?)
        }
    }
}

////////////////////////////////////////////////////////////////////////////////
/// TOML Nodelike implementation
pub mod toml {
    use super::*;
    use serde_toml::Value as Toml;
    use toml_writer::ToTomlKey;

    #[derive(Clone, Debug)]
    pub struct Value(serde_toml::Value);

    impl std::fmt::Display for Value {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::result::Result<(), std::fmt::Error> {
            self.0.fmt(f)
        }
    }

    impl Default for Value {
        fn default() -> Self {
            Value(Toml::String("".into()))
        }
    }

    /// Reads a float that hasn't been tagged as one. Rust also accepts words like
    /// `Nan` and `infinity`, which are more likely to be text.
    fn guess_float(s: &str) -> Option<f64> {
        let n = f64::from_str(s).ok()?;
        let word = s.strip_prefix(['+', '-']).unwrap_or(s);
        (n.is_finite() || word == "inf" || word == "nan").then_some(n)
    }

    fn toml_size(v: &Toml) -> usize {
        match v {
            Toml::Boolean(_)
            | Toml::Datetime(_)
            | Toml::Float(_)
            | Toml::Integer(_)
            | Toml::String(_) => 1,
            Toml::Array(vs) => vs.iter().map(toml_size).sum::<usize>() + 1,
            Toml::Table(fvs) => fvs.iter().map(|(_, v)| toml_size(v)).sum::<usize>() + 1,
        }
    }

    /// Part of an existing value.
    struct Existing<'a>(&'a Toml);

    impl Tree<Value> for Existing<'_> {
        fn layer(&self) -> io::Result<Layer<'_, Value, Self>> {
            Ok(match self.0 {
                Toml::Array(vs) => Layer::List(vs.iter().map(Existing).collect()),
                Toml::Table(fvs) => {
                    Layer::Map(fvs.iter().map(|(f, v)| (f.clone(), Existing(v))).collect())
                }
                leaf => Layer::Value(leaf),
            })
        }

        fn is_map(&self) -> bool {
            self.0.is_table()
        }
    }

    /// Writes a tree just as the `toml` crate would write its value (which needs
    /// to have all of it at once).
    struct Emitter<'a> {
        writer: &'a mut dyn io::Write,
        pretty: bool,
        /// Have we written anything?
        started: bool,
    }

    impl Emitter<'_> {
        /// Writes a table's simple values, and then its subtables.
        ///
        /// `path` is how to refer to the table in a header; it's empty for the
        /// root.
        fn table<T: Tree<Value>>(
            &mut self,
            layer: Layer<'_, Value, T>,
            path: &str,
            in_array: bool,
        ) -> io::Result<()> {
            let fts = match layer {
                Layer::Map(fts) => fts,
                Layer::Value(v @ Toml::Table(_)) => {
                    return self.table(Existing(v).layer()?, path, in_array);
                }
                Layer::Value(Toml::Array(_)) | Layer::List(_) => {
                    return Err(io::Error::other("unsupported array type"));
                }
                Layer::Bytes(_) => return Err(io::Error::other("unsupported string type")),
                Layer::Value(&ref v) | Layer::Leaf(Value(ref v)) => {
                    let typ = v.type_str();
                    return Err(io::Error::other(format!("unsupported {typ} type")));
                }
            };

            // we can skip the header if it would only be followed by others
            let mut needs_header = !path.is_empty();
            if in_array || fts.is_empty() {
                self.header(&mut needs_header, path, in_array)?;
            }

            let mut subtables = Vec::new();
            for (f, t) in &fts {
                let key = f.to_toml_key();
                if t.is_map() {
                    subtables.push((key, t, None));
                    continue;
                }

                let layer = t.layer()?;
                if is_array_of_tables(&layer) {
                    subtables.push((key, t, Some(layer)));
                    continue;
                }

                self.header(&mut needs_header, path, in_array)?;
                write!(self.writer, "{key} = ")?;
                self.inline(layer)?;
                writeln!(self.writer)?;
                self.started = true;
            }

            for (key, t, array) in subtables {
                let path = if path.is_empty() {
                    key
                } else {
                    format!("{path}.{key}")
                };
                match array {
                    Some(layer) => self.array_of_tables(layer, &path)?,
                    None => self.table(t.layer()?, &path, false)?,
                }
            }
            Ok(())
        }

        fn array_of_tables<T: Tree<Value>>(
            &mut self,
            layer: Layer<'_, Value, T>,
            path: &str,
        ) -> io::Result<()> {
            match layer {
                Layer::Value(v) => self.array_of_tables(Existing(v).layer()?, path),
                Layer::List(ts) => ts
                    .iter()
                    .try_for_each(|t| self.table(t.layer()?, path, true)),
                Layer::Leaf(_) | Layer::Bytes(_) | Layer::Map(_) => {
                    unreachable!("not an array")
                }
            }
        }

        /// Writes a table's header, unless we already have.
        fn header(&mut self, needed: &mut bool, path: &str, in_array: bool) -> io::Result<()> {
            if !std::mem::take(needed) {
                return Ok(());
            }
            if self.started {
                writeln!(self.writer)?;
            }
            self.started = true;
            if in_array {
                writeln!(self.writer, "[[{path}]]")
            } else {
                writeln!(self.writer, "[{path}]")
            }
        }

        /// Writes everything on the right of an `=`.
        fn inline<T: Tree<Value>>(&mut self, layer: Layer<'_, Value, T>) -> io::Result<()> {
            match layer {
                Layer::Value(v @ (Toml::Array(_) | Toml::Table(_))) => {
                    self.inline(Existing(v).layer()?)
                }
                Layer::Value(v) => write!(self.writer, "{v}"),
                Layer::Leaf(Value(v)) => write!(self.writer, "{v}"),
                Layer::Bytes(bytes) => {
                    let contents = base64(&bytes);
                    write!(self.writer, "\"{contents}\"")
                }
                Layer::List(ts) => {
                    let multiline = self.pretty && ts.len() > 1;
                    write!(self.writer, "[")?;
                    for (i, t) in ts.iter().enumerate() {
                        if multiline {
                            write!(self.writer, "\n    ")?;
                        } else if i > 0 {
                            write!(self.writer, ", ")?;
                        }
                        self.inline(t.layer()?)?;
                        if multiline {
                            write!(self.writer, ",")?;
                        }
                    }
                    if multiline {
                        writeln!(self.writer)?;
                    }
                    write!(self.writer, "]")
                }
                Layer::Map(fts) if fts.is_empty() => write!(self.writer, "{{}}"),
                Layer::Map(fts) => {
                    write!(self.writer, "{{")?;
                    for (i, (f, t)) in fts.iter().enumerate() {
                        if i > 0 {
                            write!(self.writer, ",")?;
                        }
                        let key = f.to_toml_key();
                        write!(self.writer, " {key} = ")?;
                        self.inline(t.layer()?)?;
                    }
                    write!(self.writer, " }}")
                }
            }
        }
    }

    /// Arrays with only tables in them get a `[[header]]` for each one; other
    /// arrays are written inline.
    fn is_array_of_tables<T: Tree<Value>>(layer: &Layer<'_, Value, T>) -> bool {
        match layer {
            Layer::Value(Toml::Array(vs)) => !vs.is_empty() && vs.iter().all(Toml::is_table),
            Layer::List(ts) => !ts.is_empty() && ts.iter().all(Tree::is_map),
            Layer::Value(_) | Layer::Leaf(_) | Layer::Bytes(_) | Layer::Map(_) => false,
        }
    }

    impl Nodelike for Value {
        fn is_dir(&self) -> bool {
            match self.0 {
                Toml::Table(_) | Toml::Array(_) => true,
                Toml::String(_)
                | Toml::Integer(_)
                | Toml::Float(_)
                | Toml::Boolean(_)
                | Toml::Datetime(_) => false,
            }
        }

        fn size(&self) -> usize {
            toml_size(&self.0)
        }

        fn node(self, config: &Config) -> Node<Self> {
            let nl = if config.add_newlines { "\n" } else { "" };

            match self.0 {
                Toml::Boolean(b) => Node::String(Typ::Boolean, format!("{b}{nl}")),
                Toml::Datetime(s) => Node::String(Typ::Datetime, s.to_string()),
                Toml::Float(n) => Node::String(Typ::Float, format!("{n}{nl}")),
                Toml::Integer(n) => Node::String(Typ::Integer, format!("{n}{nl}")),
                Toml::String(s) => {
                    Node::String(Typ::String, if s.ends_with('\n') { s } else { s + nl })
                }
                Toml::Array(vs) => Node::List(vs.into_iter().map(Value).collect()),
                Toml::Table(fvs) => {
                    Node::Map(fvs.into_iter().map(|(f, v)| (f, Value(v))).collect())
                }
            }
        }

        type Ref<'a> = &'a Toml;

        fn as_ref(&self) -> &Toml {
            &self.0
        }

        fn node_ref<'a>(
            value: Self::Ref<'a>,
            config: &Config,
        ) -> Node<Self::Ref<'a>, Cow<'a, str>> {
            match value {
                Toml::Array(vs) => Node::List(vs.iter().collect()),
                Toml::Table(fvs) => Node::Map(fvs.iter().map(|(f, v)| (f.clone(), v)).collect()),
                Toml::String(s) => Node::String(Typ::String, s.into()),
                // numbers, booleans, and dates are cheap to copy
                leaf => match Value(leaf.clone()).node(config) {
                    Node::String(typ, s) => Node::String(typ, s.into()),
                    Node::Bytes(_) | Node::List(_) | Node::Map(_) => {
                        unreachable!("only strings are left")
                    }
                },
            }
        }

        fn is_map(value: Self::Ref<'_>) -> bool {
            value.is_table()
        }

        fn from_string(typ: Typ, contents: String, _config: &Config) -> Self {
            let v = match typ {
                Typ::Auto => {
                    if contents == "true" {
                        Toml::Boolean(true)
                    } else if contents == "false" {
                        Toml::Boolean(false)
                    } else if let Ok(n) = i64::from_str(&contents) {
                        Toml::Integer(n)
                    } else if let Some(n) = guess_float(&contents) {
                        Toml::Float(n)
                    } else if let Ok(datetime) = str::parse(&contents) {
                        Toml::Datetime(datetime)
                    } else {
                        Toml::String(contents)
                    }
                }
                Typ::Boolean => {
                    if contents == "true" {
                        Toml::Boolean(true)
                    } else if contents == "false" {
                        Toml::Boolean(false)
                    } else {
                        debug!("string '{contents}' tagged as boolean");
                        Toml::String(contents)
                    }
                }
                Typ::Bytes => panic!("from_string called at typ::bytes"),
                Typ::Datetime => match str::parse(&contents) {
                    Ok(datetime) => Toml::Datetime(datetime),
                    Err(e) => {
                        debug!("string '{contents}' tagged as datetime, didn't parse: {e}");
                        Toml::String(contents)
                    }
                },
                Typ::Float => {
                    if let Ok(n) = f64::from_str(&contents) {
                        Toml::Float(n)
                    } else {
                        debug!("string '{contents}' tagged as float");
                        Toml::String(contents)
                    }
                }
                Typ::Integer => {
                    if let Ok(n) = i64::from_str(&contents) {
                        Toml::Integer(n)
                    } else {
                        debug!("string '{contents}' tagged as float");
                        Toml::String(contents)
                    }
                }
                Typ::Null => {
                    if contents.is_empty() {
                        Toml::String(contents)
                    } else {
                        debug!("string '{contents}' tagged as null");
                        Toml::String(contents)
                    }
                }
                Typ::String => Toml::String(contents),
            };

            Value(v)
        }

        fn from_reader(mut reader: impl io::Read) -> io::Result<Self> {
            let mut text = String::new();
            let _len = reader.read_to_string(&mut text)?;
            serde_toml::from_str(&text)
                .map(Value)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
        }

        fn write_tree<T: Tree<Self>>(
            tree: &T,
            writer: &mut dyn io::Write,
            config: &Config,
        ) -> io::Result<()> {
            let mut emitter = Emitter {
                writer,
                pretty: config.pretty,
                started: false,
            };
            emitter.table(tree.layer()?, "", false)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Part of a value, broken into lists and maps for the first `depth`
        /// levels, but whole below that.
        struct Pieces<'a> {
            value: &'a Toml,
            depth: usize,
        }

        impl Tree<Value> for Pieces<'_> {
            fn layer(&self) -> io::Result<Layer<'_, Value, Self>> {
                let Some(depth) = self.depth.checked_sub(1) else {
                    return Ok(Layer::Value(self.value));
                };
                let child = |value| Pieces { value, depth };
                Ok(match self.value {
                    Toml::Array(vs) => Layer::List(vs.iter().map(child).collect()),
                    Toml::Table(fvs) => {
                        Layer::Map(fvs.iter().map(|(f, v)| (f.clone(), child(v))).collect())
                    }
                    leaf => Layer::Leaf(Value(leaf.clone())),
                })
            }

            fn is_map(&self) -> bool {
                self.value.is_table()
            }
        }

        #[test]
        fn writes_what_toml_would() {
            let samples = [
                // scalars
                "a = 1\nb = -7\nc = true\nd = 1.5\ne = 3.0\nf = -0.0\ng = 1e300",
                "a = inf\nb = -inf\nc = nan",
                "a = 1979-05-27T07:32:00Z\nb = 1979-05-27T07:32:00\nc = 1979-05-27\nd = 07:32:00.5",
                r#"a = ""
                   b = "it's"
                   c = "\"quoted\""
                   d = "'both\""
                   e = "back\\slash"
                   f = "two\nlines"
                   g = "trailing\n"
                   h = "\n"
                   i = "\t\u0001é"
                   j = "'''\n\"\"\"""#,
                // keys that need quotes, including in headers
                r#""" = 1
                   "1" = 2
                   "a.b" = 3
                   "c d" = 4
                   "é" = 5
                   "\"" = 6
                   "two\nlines" = 7
                   ["x.y"."z w"]
                   a = 1
                   [["x.y"."'"]]
                   a = 1"#,
                // tables: empty, with only subtables, and with both
                "",
                "[a]",
                "[a.b.c]",
                "[a.b.c]\nd = 1",
                "z = 1\n[a]\nz = 2\n[a.b]\nc = 3\n[a.d]\n[e]\nf = 4",
                // arrays
                "a = []\nb = [1]\nc = [1, 2]\nd = [[1, 2], [], [[3, 4]]]",
                r#"a = [1, "two\nlines", {b = 3, c = [4, 5], d = {}}, [{e = 6}, {f = 7}]]"#,
                // arrays of tables
                "[[a]]",
                "[[a]]\n[[a]]\nb = 1\n[[a]]",
                "[[a]]\n[a.b]\nc = 1\n[[a]]\nd = 2\n[[a.e]]\n[[a.e]]\nf = 3\n[g]",
                "[a]\nz = 1\n[[a.b]]\nc = [{d = 1}, 2]\n[[a.b.e]]\n[a.b.e.f]\ng = 3",
            ];

            for sample in samples {
                let value = Toml::Table(serde_toml::from_str(sample).unwrap());
                for pretty in [false, true] {
                    let expected = if pretty {
                        serde_toml::to_string_pretty(&value).unwrap()
                    } else {
                        serde_toml::to_string(&value).unwrap()
                    };
                    let config = Config {
                        pretty,
                        ..Config::default()
                    };
                    for depth in 0..8 {
                        let value = &value;
                        let mut out = Vec::new();
                        Value::write_tree(&Pieces { value, depth }, &mut out, &config).unwrap();
                        let out = String::from_utf8(out).unwrap();
                        assert_eq!(out, expected, "{sample} at depth {depth}, pretty: {pretty}");
                    }
                }
            }
        }
    }
}

////////////////////////////////////////////////////////////////////////////////
/// YAML Nodelike implementation
pub mod yaml {
    use super::*;
    use std::hash::{Hash, Hasher};
    use yaml_rust::Yaml;

    #[derive(Clone, Debug)]
    pub struct Value(Yaml);

    impl std::fmt::Display for Value {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::result::Result<(), std::fmt::Error> {
            let mut emitter = yaml_rust::YamlEmitter::new(f);
            emitter.dump(&self.0).map_err(|e| match e {
                yaml_rust::EmitError::FmtError(e) => e,
                yaml_rust::EmitError::BadHashmapKey => {
                    panic!("unrecoverable YAML display error: BadHashmapKey")
                }
            })
        }
    }

    impl Default for Value {
        fn default() -> Self {
            Value(Yaml::Null)
        }
    }

    /// Displays a value for use inside of a larger one: without the leading
    /// `---`, and with everything after the first line indented.
    struct Nested<'a> {
        value: &'a Yaml,
        level: usize,
    }

    impl std::fmt::Display for Nested<'_> {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            struct Indenter<'a, 'b> {
                f: &'a mut std::fmt::Formatter<'b>,
                level: usize,
                in_header: bool,
            }

            impl std::fmt::Write for Indenter<'_, '_> {
                fn write_str(&mut self, mut s: &str) -> std::fmt::Result {
                    if self.in_header {
                        let Some((_, rest)) = s.split_once('\n') else {
                            return Ok(());
                        };
                        self.in_header = false;
                        s = rest;
                    }

                    // newlines in strings are escaped, so these are all ours
                    for line in s.split_inclusive('\n') {
                        self.f.write_str(line)?;
                        if line.ends_with('\n') {
                            let indent = Indent(self.level);
                            write!(self.f, "{indent}")?;
                        }
                    }
                    Ok(())
                }
            }

            let mut writer = Indenter {
                f,
                level: self.level,
                in_header: true,
            };
            yaml_rust::YamlEmitter::new(&mut writer)
                .dump(&add_quotes(self.value))
                .map_err(|_| std::fmt::Error)
        }
    }

    /// `yaml_rust` would write some strings (like `0o17`) without quotes, and then
    /// read them back as numbers.
    fn is_misread(s: &str) -> bool {
        // it already puts quotes around anything else that looks like a number
        s.starts_with(['0', '+']) && Yaml::from_str(s).as_str().is_none()
    }

    fn has_misread(v: &Yaml) -> bool {
        match v {
            Yaml::String(s) => is_misread(s),
            Yaml::Array(vs) => vs.iter().any(has_misread),
            Yaml::Hash(fvs) => fvs.iter().any(|(f, v)| has_misread(f) || has_misread(v)),
            Yaml::Real(_)
            | Yaml::Integer(_)
            | Yaml::Boolean(_)
            | Yaml::Alias(_)
            | Yaml::Null
            | Yaml::BadValue => false,
        }
    }

    /// Puts quotes around strings that would be misread. This only copies values
    /// that have any, which are rare.
    fn add_quotes(v: &Yaml) -> Cow<'_, Yaml> {
        fn quote(v: &Yaml) -> Yaml {
            match v {
                // reals are written as they are
                Yaml::String(s) if is_misread(s) => Yaml::Real(format!("\"{s}\"")),
                Yaml::Array(vs) => Yaml::Array(vs.iter().map(quote).collect()),
                Yaml::Hash(fvs) => {
                    Yaml::Hash(fvs.iter().map(|(f, v)| (quote(f), quote(v))).collect())
                }
                leaf => leaf.clone(),
            }
        }

        if has_misread(v) {
            Cow::Owned(quote(v))
        } else {
            Cow::Borrowed(v)
        }
    }

    struct Indent(usize);

    impl std::fmt::Display for Indent {
        fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
            let width = self.0 * 2;
            write!(f, "{:width$}", "")
        }
    }

    /// Writes a tree just as `YamlEmitter` would write its value (which needs to
    /// have all of it at once), except for `add_quotes`.
    fn emit<T: Tree<Value>>(
        layer: &Layer<'_, Value, T>,
        writer: &mut dyn io::Write,
        level: usize,
    ) -> io::Result<()> {
        match layer {
            Layer::Value(value) => {
                let nested = Nested { value, level };
                write!(writer, "{nested}")
            }
            Layer::Leaf(Value(value)) => {
                let nested = Nested { value, level };
                write!(writer, "{nested}")
            }
            // always quoted, since unquoted base64 could look like (say) a number
            Layer::Bytes(bytes) => {
                let contents = base64(bytes);
                write!(writer, "\"{contents}\"")
            }
            Layer::List(ts) if ts.is_empty() => write!(writer, "[]"),
            Layer::List(ts) => {
                for (i, t) in ts.iter().enumerate() {
                    if i > 0 {
                        let indent = Indent(level);
                        write!(writer, "\n{indent}")?;
                    }
                    write!(writer, "- ")?;
                    emit(&t.layer()?, writer, level + 1)?;
                }
                Ok(())
            }
            Layer::Map(fts) if fts.is_empty() => write!(writer, "{{}}"),
            Layer::Map(fts) => {
                for (i, (f, t)) in fts.iter().enumerate() {
                    if i > 0 {
                        let indent = Indent(level);
                        write!(writer, "\n{indent}")?;
                    }
                    let value = &Yaml::String(f.clone());
                    let name = Nested { value, level };
                    write!(writer, "{name}:")?;

                    let layer = t.layer()?;
                    let is_block = match &layer {
                        Layer::Leaf(_) | Layer::Bytes(_) => false,
                        Layer::Value(v) => match v {
                            Yaml::Array(vs) => !vs.is_empty(),
                            Yaml::Hash(fvs) => !fvs.is_empty(),
                            _ => false,
                        },
                        Layer::List(ts) => !ts.is_empty(),
                        Layer::Map(fts) => !fts.is_empty(),
                    };
                    if is_block {
                        let indent = Indent(level + 1);
                        write!(writer, "\n{indent}")?;
                    } else {
                        write!(writer, " ")?;
                    }
                    emit(&layer, writer, level + 1)?;
                }
                Ok(())
            }
        }
    }

    // yaml-rust can return a successful parse with BadValue in place of a
    // scalar it couldn't convert. Check before unpacking any part of the input.
    fn has_bad_value(v: &Yaml) -> bool {
        match v {
            Yaml::BadValue => true,
            Yaml::Array(vs) => vs.iter().any(has_bad_value),
            Yaml::Hash(fvs) => fvs
                .iter()
                .any(|(k, v)| has_bad_value(k) || has_bad_value(v)),
            Yaml::Real(_)
            | Yaml::Integer(_)
            | Yaml::String(_)
            | Yaml::Boolean(_)
            | Yaml::Alias(_)
            | Yaml::Null => false,
        }
    }

    fn yaml_size(v: &Yaml) -> usize {
        match v {
            Yaml::Real(_)
            | Yaml::Integer(_)
            | Yaml::String(_)
            | Yaml::Boolean(_)
            | Yaml::Null
            | Yaml::BadValue
            | Yaml::Alias(_) => 1,
            Yaml::Array(vs) => vs.iter().map(yaml_size).sum::<usize>() + 1,
            Yaml::Hash(fvs) => fvs.iter().map(|(_, v)| yaml_size(v)).sum::<usize>() + 1,
        }
    }

    fn yaml_key_to_string(v: Yaml) -> String {
        match v {
            Yaml::Boolean(b) => format!("{b}"),
            Yaml::Real(s) => s,
            Yaml::Integer(n) => format!("{n}"),
            Yaml::String(s) => s,
            Yaml::Alias(n) => format!("alias{n}"),
            Yaml::Array(vs) => {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                vs.hash(&mut hasher);
                format!("{}", hasher.finish())
            }
            Yaml::Hash(fvs) => {
                let mut hasher = std::collections::hash_map::DefaultHasher::new();
                fvs.hash(&mut hasher);
                format!("{}", hasher.finish())
            }
            Yaml::Null => "null".into(),
            Yaml::BadValue => "badvalue".into(),
        }
    }

    impl Nodelike for Value {
        fn is_dir(&self) -> bool {
            match &self.0 {
                Yaml::Array(_) | Yaml::Hash(_) => true,
                Yaml::Real(_)
                | Yaml::Integer(_)
                | Yaml::String(_)
                | Yaml::Boolean(_)
                | Yaml::Alias(_)
                | Yaml::Null
                | Yaml::BadValue => false,
            }
        }

        fn size(&self) -> usize {
            yaml_size(&self.0)
        }

        fn node(self, config: &Config) -> Node<Self> {
            let nl = if config.add_newlines { "\n" } else { "" };

            match self.0 {
                Yaml::Null => Node::String(Typ::Null, "".into()),
                Yaml::Boolean(b) => Node::String(Typ::Boolean, format!("{b}{nl}")),
                Yaml::Real(s) => Node::String(Typ::Float, s + nl),
                Yaml::Integer(n) => Node::String(Typ::Integer, format!("{n}{nl}")),
                Yaml::String(s) => {
                    Node::String(Typ::String, if s.ends_with('\n') { s } else { s + nl })
                }
                Yaml::Array(vs) => Node::List(vs.into_iter().map(Value).collect()),
                Yaml::Hash(fvs) => Node::Map(
                    fvs.into_iter()
                        .map(|(k, v)| (yaml_key_to_string(k), Value(v)))
                        .collect(),
                ),
                // ??? 2021-06-21 support aliases w/hard links?
                Yaml::Alias(n) => Node::Bytes(format!("alias{n}{nl}").into_bytes()),
                Yaml::BadValue => Node::Bytes("bad YAML value".into()),
            }
        }

        type Ref<'a> = &'a Yaml;

        fn as_ref(&self) -> &Yaml {
            &self.0
        }

        fn node_ref<'a>(
            value: Self::Ref<'a>,
            config: &Config,
        ) -> Node<Self::Ref<'a>, Cow<'a, str>> {
            match value {
                Yaml::Array(vs) => Node::List(vs.iter().collect()),
                Yaml::Hash(fvs) => Node::Map(
                    fvs.iter()
                        .map(|(f, v)| (yaml_key_to_string(f.clone()), v))
                        .collect(),
                ),
                Yaml::String(s) => Node::String(Typ::String, s.into()),
                // everything else is small (bytes here are just our placeholders for
                // aliases and bad values)
                leaf => match Value(leaf.clone()).node(config) {
                    Node::String(typ, s) => Node::String(typ, s.into()),
                    Node::Bytes(b) => Node::Bytes(b),
                    Node::List(_) | Node::Map(_) => unreachable!("leaf with children"),
                },
            }
        }

        fn is_map(value: Self::Ref<'_>) -> bool {
            match value {
                Yaml::Hash(_) => true,
                Yaml::Real(_)
                | Yaml::Integer(_)
                | Yaml::String(_)
                | Yaml::Boolean(_)
                | Yaml::Array(_)
                | Yaml::Alias(_)
                | Yaml::Null
                | Yaml::BadValue => false,
            }
        }

        fn from_string(typ: Typ, contents: String, _config: &Config) -> Self {
            match typ {
                Typ::Auto => {
                    if contents.is_empty() {
                        Value(Yaml::Null)
                    } else if contents == "true" {
                        Value(Yaml::Boolean(true))
                    } else if contents == "false" {
                        Value(Yaml::Boolean(false))
                    } else if let Ok(n) = i64::from_str(&contents) {
                        Value(Yaml::Integer(n))
                    } else if let Ok(_n) = f64::from_str(&contents) {
                        Value(Yaml::Real(contents))
                    } else {
                        Value(Yaml::String(contents))
                    }
                }
                Typ::Boolean => {
                    if contents == "true" {
                        Value(Yaml::Boolean(true))
                    } else if contents == "false" {
                        Value(Yaml::Boolean(false))
                    } else {
                        debug!("string '{contents}' tagged as boolean");
                        Value(Yaml::String(contents))
                    }
                }
                Typ::Bytes => panic!("from_string called at typ::bytes"),
                Typ::Datetime => Value(Yaml::String(contents)),
                Typ::Float => {
                    if let Ok(_n) = f64::from_str(&contents) {
                        Value(Yaml::Real(contents))
                    } else {
                        debug!("string '{contents}' tagged as float");
                        Value(Yaml::String(contents))
                    }
                }
                Typ::Integer => {
                    if let Ok(n) = i64::from_str(&contents) {
                        Value(Yaml::Integer(n))
                    } else {
                        debug!("string '{contents}' tagged as float");
                        Value(Yaml::String(contents))
                    }
                }
                Typ::Null => {
                    if contents.is_empty() {
                        Value(Yaml::Null)
                    } else {
                        debug!("string '{contents}' tagged as null");
                        Value(Yaml::String(contents))
                    }
                }
                Typ::String => Value(Yaml::String(contents)),
            }
        }

        fn from_reader(mut reader: impl io::Read) -> io::Result<Self> {
            let mut text = String::new();
            let _len = reader.read_to_string(&mut text)?;
            let vs = yaml_rust::YamlLoader::load_from_str(&text)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
            if vs.iter().any(has_bad_value) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    "invalid YAML value",
                ));
            }
            Ok(Value(if vs.len() == 1 {
                vs.into_iter().next().unwrap()
            } else {
                Yaml::Array(vs)
            }))
        }

        fn write_tree<T: Tree<Self>>(
            tree: &T,
            writer: &mut dyn io::Write,
            _config: &Config,
        ) -> io::Result<()> {
            writeln!(writer, "---")?;
            emit(&tree.layer()?, writer, 0)?;
            writeln!(writer)
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        /// Part of a value, broken into lists and maps for the first `depth`
        /// levels, but whole below that.
        struct Pieces {
            value: Value,
            depth: usize,
        }

        impl Tree<Value> for Pieces {
            fn layer(&self) -> io::Result<Layer<'_, Value, Self>> {
                let Some(depth) = self.depth.checked_sub(1) else {
                    return Ok(Layer::Value(self.value.as_ref()));
                };
                let child = |v: &Yaml| Pieces {
                    value: Value(v.clone()),
                    depth,
                };
                Ok(match &self.value.0 {
                    Yaml::Array(vs) => Layer::List(vs.iter().map(child).collect()),
                    Yaml::Hash(fvs) => Layer::Map(
                        fvs.iter()
                            .map(|(f, v)| (f.as_str().unwrap().to_string(), child(v)))
                            .collect(),
                    ),
                    leaf => Layer::Leaf(Value(leaf.clone())),
                })
            }

            fn is_map(&self) -> bool {
                Value::is_map(self.value.as_ref())
            }
        }

        #[test]
        fn rejects_bad_yaml_values() {
            for sample in [
                "!!int foo",
                "a: !!int foo",
                "[1, !!bool foo]",
                "a: [null, {b: !!float foo}]",
                "---\na: 1\n---\n!!null foo",
            ] {
                let err = Value::from_reader(sample.as_bytes()).unwrap_err();
                assert_eq!(err.kind(), io::ErrorKind::InvalidData, "{sample}");
            }
        }

        #[test]
        fn reads_valid_yaml_values() {
            let sample = "[!!int 42, null, 'bad YAML value']";
            let value = Value::from_reader(sample.as_bytes()).unwrap();
            assert_eq!(
                value.0,
                Yaml::Array(vec![
                    Yaml::Integer(42),
                    Yaml::Null,
                    Yaml::String("bad YAML value".into()),
                ])
            );
        }

        #[test]
        fn writes_what_yaml_rust_would() {
            let samples = [
                // scalars, some of which need quotes to stay strings
                "plain",
                "~",
                "[1, -7, 1.5, 1e300, .inf, .nan, true, false, null]",
                r#"["", " ", "1", "1.5", "true", "null", "~", "yes", "0x1f", "1979-05-27"]"#,
                r##"["- a", "a: b", "#c", "[d]", "{e}", "&f", "*g", "!h", "'", "\"", "\\", "é"]"##,
                r#"["two\nlines", "trailing\n", "\n", "\t", "\u0001"]"#,
                // keys that need quotes
                r##"{"": 1, "1": 2, "true": 3, "a: b": 4, "#": 5, "two\nlines": 6, "é": 7, "d e": 8}"##,
                // empty lists and maps
                "[]",
                "{}",
                "[[], {}, [[]], [{}]]",
                "{a: [], b: {}, c: {d: []}, e: {f: {}}}",
                // nesting
                "[[1, 2], [[3], [4, [5, 6]]], 7]",
                "[{a: 1, b: 2}, {c: {d: 3, e: 4}, f: [5, 6]}, {g: [{h: 7, i: 8}]}]",
                "{a: {b: {c: {d: 1, e: 2}, f: 3}, g: 4}, h: 5}",
                r#"{a: [1, [2, "3\n"], {b: 4, "5": [6, {c: "7", d: []}]}], e: "two\nlines"}"#,
            ];

            for sample in samples {
                let value = Value::from_reader(sample.as_bytes()).unwrap();
                let expected = format!("{value}\n");
                for depth in 0..8 {
                    let value = value.clone();
                    let mut out = Vec::new();
                    Value::write_tree(&Pieces { value, depth }, &mut out, &Config::default())
                        .unwrap();
                    let out = String::from_utf8(out).unwrap();
                    assert_eq!(out, expected, "{sample} at depth {depth}");
                }
            }
        }

        #[test]
        fn strings_are_still_strings() {
            let misread = [
                "0o17", "0o+7", "++5", "+.inf", "0x1f", "+5", "017", "NaN", "1e5",
            ];
            let array = Yaml::Array(misread.map(|s| Yaml::String(s.into())).into());
            let hash = misread.map(|s| (Yaml::String(s.into()), array.clone()));
            let value = Value(Yaml::Hash(hash.into_iter().collect()));

            for depth in 0..4 {
                let value = value.clone();
                let expected = value.0.clone();
                let mut out = Vec::new();
                Value::write_tree(&Pieces { value, depth }, &mut out, &Config::default()).unwrap();
                let read = Value::from_reader(out.as_slice()).unwrap();
                assert_eq!(read.0, expected, "at depth {depth}");
            }
        }
    }
}
