use std::iter::Peekable;
use std::str::Chars;

use super::signs::{alphabet, sign};
use super::{Math, Sign};

const DEEP: u32 = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
enum Token {
    Command(String),
    Open,
    Close,
    Up,
    Down,
    Cell,
    Row,
    Space,
    Char(char),
}

struct Tokens<'a>(Peekable<Chars<'a>>);

impl Iterator for Tokens<'_> {
    type Item = Token;

    fn next(&mut self) -> Option<Token> {
        let c = self.0.next()?;
        Some(match c {
            '{' => Token::Open,
            '}' => Token::Close,
            '^' => Token::Up,
            '_' => Token::Down,
            '&' => Token::Cell,
            '~' => Token::Command(" ".into()),
            c if c.is_whitespace() => {
                while self.0.next_if(|c| c.is_whitespace()).is_some() {}
                Token::Space
            }
            '%' => {
                self.0.by_ref().find(|c| *c == '\n');
                Token::Space
            }
            '\\' => match self.0.next()? {
                '\\' => Token::Row,
                c if c.is_ascii_alphabetic() => {
                    let mut name = String::from(c);
                    while let Some(c) = self.0.next_if(char::is_ascii_alphabetic) {
                        name.push(c);
                    }
                    self.0.next_if_eq(&'*');
                    while self.0.next_if(|c| c.is_whitespace()).is_some() {}
                    Token::Command(name)
                }
                other => Token::Command(other.to_string()),
            },
            c => Token::Char(c),
        })
    }
}

pub struct Reader<'a> {
    tokens: Peekable<Tokens<'a>>,
    deep: u32,
}

enum End {
    Text,
    Group,
    Fence,
    Grid,
    Bracket,
}

type Cells = Vec<Vec<Math>>;

fn space(eighteenths: u8) -> Math {
    Math::Space { width: eighteenths }
}

fn symbol(text: impl Into<String>, sign: Sign) -> Math {
    Math::Symbol {
        text: text.into(),
        sign,
    }
}

fn single(c: char) -> Math {
    match c {
        '-' => symbol("−", Sign::Between),
        '*' => symbol("∗", Sign::Between),
        '+' | '=' | '<' | '>' | ':' | '≤' | '≥' | '≠' | '→' | '∈' | '×' | '·' => symbol(c, Sign::Between),
        ',' | ';' => symbol(c, Sign::Comma),
        '\'' => symbol("′", Sign::Plain),
        c if c.is_alphabetic() => symbol(c, Sign::Letter),
        c => symbol(c, Sign::Plain),
    }
}

impl<'a> Reader<'a> {
    pub fn new(text: &'a str) -> Self {
        Self {
            tokens: Tokens(text.chars().peekable()).peekable(),
            deep: 0,
        }
    }

    pub fn all(&mut self) -> Vec<Math> {
        let mut out = Vec::new();
        while self.tokens.peek().is_some() {
            out.append(&mut self.list(&End::Text));
            if matches!(self.tokens.next(), Some(Token::Row)) {
                out.push(space(18));
            }
        }
        out
    }

    fn ends(&mut self, end: &End) -> bool {
        match (self.tokens.peek(), end) {
            (None | Some(Token::Row), _)
            | (Some(Token::Close), End::Text | End::Group)
            | (Some(Token::Cell), End::Grid)
            | (Some(Token::Char(']')), End::Bracket) => true,
            (Some(Token::Command(name)), End::Fence) => name == "right",
            (Some(Token::Command(name)), End::Grid) => name == "end",
            _ => false,
        }
    }

    fn list(&mut self, end: &End) -> Vec<Math> {
        let mut out: Vec<Math> = Vec::new();
        while !self.ends(end) {
            match self.tokens.peek() {
                Some(Token::Up | Token::Down | Token::Char('\'')) => {
                    let base = out.pop();
                    let script = self.scripts(base);
                    out.push(script);
                }
                _ => out.extend(self.atom()),
            }
        }
        leading(&mut out);
        out
    }

    fn scripts(&mut self, base: Option<Math>) -> Math {
        let (mut up, mut under) = (Vec::new(), Vec::new());
        loop {
            while self.tokens.next_if_eq(&Token::Space).is_some() {}
            if self.tokens.next_if_eq(&Token::Up).is_some() {
                up.append(&mut self.argument());
            } else if self.tokens.next_if_eq(&Token::Down).is_some() {
                under.append(&mut self.argument());
            } else if self.tokens.next_if_eq(&Token::Char('\'')).is_some() {
                up.push(symbol("′", Sign::Plain));
            } else {
                break;
            }
        }
        let limits = matches!(&base, Some(Math::Symbol { text, sign: Sign::Large }) if !text.contains(['∫', '∬', '∭', '∮']))
            || matches!(&base, Some(Math::Symbol { sign: Sign::Under, .. }));
        let base = base.into_iter().collect();
        if limits {
            Math::Stack { base, over: up, under }
        } else {
            Math::Script { base, up, under }
        }
    }

    fn argument(&mut self) -> Vec<Math> {
        while self.tokens.next_if_eq(&Token::Space).is_some() {}
        if self.deep > DEEP {
            self.tokens.next();
            return Vec::new();
        }
        self.deep += 1;
        let out = self.given();
        self.deep -= 1;
        out
    }

    fn given(&mut self) -> Vec<Math> {
        if self.tokens.next_if_eq(&Token::Open).is_some() {
            return self.group();
        }
        if matches!(self.tokens.peek(), Some(Token::Close | Token::Row | Token::Cell)) {
            return Vec::new();
        }
        self.atom().into_iter().collect()
    }

    fn group(&mut self) -> Vec<Math> {
        let mut out = self.list(&End::Group);
        while self.tokens.next_if_eq(&Token::Row).is_some() {
            out.append(&mut self.list(&End::Group));
        }
        self.tokens.next_if_eq(&Token::Close);
        out
    }

    fn words(&mut self) -> String {
        let (mut out, mut open) = (String::new(), 1_u32);
        for token in self.tokens.by_ref() {
            match token {
                Token::Open => open += 1,
                Token::Close => {
                    open -= 1;
                    if open == 0 {
                        break;
                    }
                }
                Token::Space | Token::Row => out.push(' '),
                Token::Char(c) => out.push(c),
                Token::Up => out.push('^'),
                Token::Down => out.push('_'),
                Token::Cell => out.push('&'),
                Token::Command(name) if name.len() == 1 => out.push_str(&name),
                Token::Command(name) => out.push_str(&sign(&name).map_or(name, |(s, _)| s)),
            }
        }
        out
    }

    fn named(&mut self) -> String {
        if self.tokens.next_if_eq(&Token::Open).is_some() {
            return self.words();
        }
        match self.tokens.next() {
            Some(Token::Char(c)) => c.to_string(),
            _ => String::new(),
        }
    }

    fn atom(&mut self) -> Option<Math> {
        let token = self.tokens.next()?;
        if self.deep > DEEP {
            return None;
        }
        self.deep += 1;
        let out = self.part(token);
        self.deep -= 1;
        out
    }

    fn part(&mut self, token: Token) -> Option<Math> {
        Some(match token {
            Token::Open => Math::Row { items: self.group() },
            Token::Char(c) if c.is_ascii_digit() => {
                let mut number = String::from(c);
                while let Some(Token::Char(c)) = self
                    .tokens
                    .next_if(|t| matches!(t, Token::Char(c) if c.is_ascii_digit() || *c == '.'))
                {
                    number.push(c);
                }
                symbol(number, Sign::Plain)
            }
            Token::Char(c) => single(c),
            Token::Command(name) => return self.command(&name),
            Token::Up | Token::Down | Token::Cell | Token::Row | Token::Close | Token::Space => return None,
        })
    }

    fn command(&mut self, name: &str) -> Option<Math> {
        if let Some((text, sign)) = sign(name) {
            return Some(symbol(text, sign));
        }
        Some(match name {
            "sqrt" => self.root(),
            "left" => self.fence(),
            "begin" => self.grid(),
            "text" | "textrm" | "mathrm" | "operatorname" | "textit" | "mathit" | "mathsf" | "mathtt" | "texttt"
            | "mbox" | "rm" => symbol(self.named(), Sign::Name),
            "mathbb" | "mathcal" | "mathscr" | "mathfrak" | "mathbf" | "boldsymbol" | "bm" | "textbf" => {
                let text = self.named();
                symbol(text.chars().map(|c| alphabet(name, c)).collect::<String>(), Sign::Plain)
            }
            "hat" | "widehat" => self.marked("^"),
            "bar" | "overline" => self.marked("‾"),
            "vec" | "overrightarrow" => self.marked("→"),
            "tilde" | "widetilde" => self.marked("~"),
            "dot" => self.marked("˙"),
            "ddot" => self.marked("¨"),
            "," | ":" => space(3),
            ";" | ">" => space(5),
            " " => space(6),
            "quad" => space(18),
            "qquad" => space(36),
            "!" | "limits" | "nolimits" | "textstyle" | "scriptstyle" | "nonumber" | "notag" | "hline" | "big"
            | "Big" | "bigg" | "Bigg" | "bigl" | "bigr" | "Bigl" | "Bigr" | "biggl" | "biggr" | "middle" | "right" => {
                return None;
            }
            "not" => return self.atom().map(|m| crossed(&m)),
            "label" | "tag" | "color" | "hspace" | "vspace" | "phantom" => {
                self.named();
                return None;
            }
            "|" => symbol("‖", Sign::Plain),
            one if one.chars().all(|c| !c.is_alphabetic()) => symbol(one, Sign::Plain),
            other => {
                return self
                    .shape(other)
                    .or_else(|| Some(symbol(format!("\\{other}"), Sign::Name)));
            }
        })
    }

    fn shape(&mut self, name: &str) -> Option<Math> {
        Some(match name {
            "frac" | "dfrac" | "tfrac" | "cfrac" => Math::Fraction {
                over: self.argument(),
                under: self.argument(),
                bar: true,
            },
            "binom" | "dbinom" | "tbinom" => Math::Fence {
                open: "(".into(),
                body: vec![Math::Fraction {
                    over: self.argument(),
                    under: self.argument(),
                    bar: false,
                }],
                close: ")".into(),
            },
            "underline" | "underbrace" | "overbrace" | "boxed" | "displaystyle" | "mathop" => {
                Math::Row { items: self.argument() }
            }
            "overset" | "stackrel" => {
                let over = self.argument();
                let (base, under) = (self.argument(), Vec::new());
                Math::Stack { base, over, under }
            }
            "underset" => {
                let under = self.argument();
                let (base, over) = (self.argument(), Vec::new());
                Math::Stack { base, over, under }
            }
            "pmod" => Math::Row {
                items: [symbol("(mod ", Sign::Name)]
                    .into_iter()
                    .chain(self.argument())
                    .chain([symbol(")", Sign::Plain)])
                    .collect(),
            },
            _ => return None,
        })
    }

    fn marked(&mut self, mark: &str) -> Math {
        Math::Accent {
            mark: mark.into(),
            body: self.argument(),
        }
    }

    fn root(&mut self) -> Math {
        let mut index = Vec::new();
        if self.tokens.next_if_eq(&Token::Char('[')).is_some() {
            index = self.list(&End::Bracket);
            self.tokens.next_if_eq(&Token::Char(']'));
        }
        let body = self.argument();
        Math::Root { index, body }
    }

    fn delimiter(&mut self) -> String {
        while self.tokens.next_if_eq(&Token::Space).is_some() {}
        match self.tokens.next() {
            Some(Token::Char('.')) | None => String::new(),
            Some(Token::Char(c)) => c.to_string(),
            Some(Token::Command(name)) => match name.as_str() {
                "{" | "}" => name,
                "|" => "‖".into(),
                other => sign(other).map_or_else(String::new, |(s, _)| s),
            },
            Some(_) => String::new(),
        }
    }

    fn fence(&mut self) -> Math {
        let open = self.delimiter();
        let body = self.list(&End::Fence);
        let ours = |t: &Token| matches!(t, Token::Command(name) if name == "right");
        let close = if self.tokens.next_if(ours).is_some() {
            self.delimiter()
        } else {
            String::new()
        };
        Math::Fence { open, body, close }
    }

    fn grid(&mut self) -> Math {
        let kind = self.named();
        let kind = kind.trim_end_matches('*');
        if matches!(kind, "array" | "alignedat") && self.tokens.next_if_eq(&Token::Open).is_some() {
            self.words();
        }
        let mut rows: Vec<Cells> = vec![Vec::new()];
        while self.tokens.peek().is_some() {
            let cell = self.list(&End::Grid);
            if let Some(row) = rows.last_mut() {
                row.push(cell);
            }
            match self.tokens.next() {
                Some(Token::Row) => rows.push(Vec::new()),
                Some(Token::Cell) => {}
                _ => break,
            }
        }
        self.named();
        rows.retain(|r| r.iter().any(|c| !c.is_empty()));
        let (open, close) = match kind {
            "pmatrix" => ("(", ")"),
            "bmatrix" => ("[", "]"),
            "Bmatrix" => ("{", "}"),
            "vmatrix" => ("|", "|"),
            "Vmatrix" => ("‖", "‖"),
            "cases" => ("{", ""),
            _ => ("", ""),
        };
        let equations = kind.starts_with("align") || matches!(kind, "split" | "eqnarray" | "gathered" | "gather");
        let grid = Math::Grid { rows, equations };
        if open.is_empty() && close.is_empty() {
            return grid;
        }
        Math::Fence {
            open: open.into(),
            body: vec![grid],
            close: close.into(),
        }
    }
}

fn leading(items: &mut [Math]) {
    let mut starts = true;
    for item in items {
        match item {
            Math::Symbol { text, sign } if starts && matches!(text.as_str(), "−" | "+" | "±" | "∓") => {
                *sign = Sign::Plain;
            }
            Math::Space { .. } => {}
            Math::Symbol { sign, .. } => starts = matches!(sign, Sign::Between | Sign::Comma),
            _ => starts = false,
        }
    }
}

fn crossed(of: &Math) -> Math {
    let Math::Symbol { text, sign } = of else {
        return of.clone();
    };
    let text = match text.as_str() {
        "=" => "≠".into(),
        "∈" => "∉".into(),
        "∣" => "∤".into(),
        "⊂" => "⊄".into(),
        other => format!("{other}\u{338}"),
    };
    symbol(text, *sign)
}
