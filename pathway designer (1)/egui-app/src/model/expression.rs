use std::collections::BTreeSet;

#[derive(Clone, Debug, PartialEq)]
pub enum Expr {
    Number(f64),
    Symbol(String),
    Unary(String, Box<Expr>),
    Binary(String, Box<Expr>, Box<Expr>),
    Call(String, Vec<Expr>),
}

impl Expr {
    pub fn parse(source: &str) -> Result<Self, String> {
        let tokens = crate::antimony::lex(source).map_err(|e| e.to_string())?;
        let tokens: Vec<_> = tokens.into_iter().filter(|t| t.text != "\n").collect();
        if tokens.len() > 512 {
            return Err("Expression exceeds 512 tokens.".into());
        }
        let mut parser = Parser {
            tokens: &tokens,
            pos: 0,
        };
        let expr = parser.expression(0, 0)?;
        if parser.pos != tokens.len() {
            return Err(format!(
                "Unexpected expression token '{}'.",
                tokens[parser.pos].text
            ));
        }
        Ok(expr)
    }

    pub fn symbols(&self, out: &mut BTreeSet<String>) {
        match self {
            Self::Symbol(s) => {
                out.insert(s.clone());
            }
            Self::Unary(_, a) => a.symbols(out),
            Self::Binary(_, a, b) => {
                a.symbols(out);
                b.symbols(out);
            }
            Self::Call(_, args) => args.iter().for_each(|a| a.symbols(out)),
            Self::Number(_) => {}
        }
    }

    pub fn evaluate(
        &self,
        resolve: &mut impl FnMut(&str) -> Result<f64, String>,
    ) -> Result<f64, String> {
        let value = match self {
            Self::Number(n) => *n,
            Self::Symbol(s) => match s.as_str() {
                "pi" => std::f64::consts::PI,
                "e" | "exponentiale" => std::f64::consts::E,
                "true" | "True" => 1.0,
                "false" | "False" => 0.0,
                _ => resolve(s)?,
            },
            Self::Unary(op, a) => {
                let a = a.evaluate(resolve)?;
                match op.as_str() {
                    "-" => -a,
                    "!" => f64::from(a == 0.0),
                    _ => a,
                }
            }
            Self::Binary(op, a, b) => {
                let a = a.evaluate(resolve)?;
                if op == "&&" && a == 0.0 {
                    return Ok(0.0);
                }
                if op == "||" && a != 0.0 {
                    return Ok(1.0);
                }
                let b = b.evaluate(resolve)?;
                match op.as_str() {
                    "+" => a + b,
                    "-" => a - b,
                    "*" => a * b,
                    "/" => a / b,
                    "^" => a.powf(b),
                    "<" => f64::from(a < b),
                    "<=" => f64::from(a <= b),
                    ">" => f64::from(a > b),
                    ">=" => f64::from(a >= b),
                    "==" => f64::from(a == b),
                    "!=" => f64::from(a != b),
                    "&&" => f64::from(b != 0.0),
                    "||" => f64::from(b != 0.0),
                    _ => return Err(format!("Unsupported operator {op}.")),
                }
            }
            Self::Call(name, args) if name == "piecewise" => {
                for pair in args.chunks(2) {
                    if pair.len() == 1 || pair[1].evaluate(resolve)? != 0.0 {
                        return pair[0].evaluate(resolve);
                    }
                }
                return Err("piecewise has no matching branch.".into());
            }
            Self::Call(name, args) => {
                let a = args
                    .iter()
                    .map(|a| a.evaluate(resolve))
                    .collect::<Result<Vec<_>, _>>()?;
                match name.as_str() {
                    "exp" => a[0].exp(),
                    "ln" | "log" => a[0].ln(),
                    "log10" => a[0].log10(),
                    "sqrt" => a[0].sqrt(),
                    "abs" => a[0].abs(),
                    "sin" => a[0].sin(),
                    "cos" => a[0].cos(),
                    "tan" => a[0].tan(),
                    "floor" => a[0].floor(),
                    "ceil" | "ceiling" => a[0].ceil(),
                    "pow" | "power" => a[0].powf(a[1]),
                    "min" => a.into_iter().fold(f64::INFINITY, f64::min),
                    "max" => a.into_iter().fold(f64::NEG_INFINITY, f64::max),
                    _ => return Err(format!("Unsupported function {name}.")),
                }
            }
        };
        if value.is_finite() {
            Ok(value)
        } else {
            Err("Expression produced a non-finite value.".into())
        }
    }
}

impl std::fmt::Display for Expr {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Number(n) => write!(f, "{n}"),
            Self::Symbol(s) => write!(f, "{s}"),
            Self::Unary(op, a) => write!(f, "({op}{a})"),
            Self::Binary(op, a, b) => write!(f, "({a} {op} {b})"),
            Self::Call(name, args) => write!(
                f,
                "{name}({})",
                args.iter()
                    .map(ToString::to_string)
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        }
    }
}

struct Parser<'a> {
    tokens: &'a [crate::antimony::Token],
    pos: usize,
}

impl Parser<'_> {
    fn peek(&self) -> &str {
        self.tokens.get(self.pos).map_or("", |t| t.text.as_str())
    }
    fn take(&mut self) -> String {
        let text = self.peek().to_owned();
        self.pos += 1;
        text
    }
    fn expression(&mut self, min: u8, depth: usize) -> Result<Expr, String> {
        if depth > 128 {
            return Err("Expression nesting exceeds 128.".into());
        }
        let token = self.take();
        let mut left = if ["+", "-", "!"].contains(&token.as_str()) {
            Expr::Unary(token, Box::new(self.expression(13, depth + 1)?))
        } else if token == "(" {
            let expr = self.expression(0, depth + 1)?;
            if self.take() != ")" {
                return Err("Expected ')'.".into());
            }
            expr
        } else if let Ok(n) = token.parse::<f64>() {
            if !n.is_finite() {
                return Err("Numeric literal must be finite.".into());
            }
            Expr::Number(n)
        } else if super::identifier(&token) {
            if self.peek() == "(" {
                self.take();
                let mut args = Vec::new();
                if self.peek() != ")" {
                    loop {
                        args.push(self.expression(0, depth + 1)?);
                        if self.peek() != "," {
                            break;
                        }
                        self.take();
                    }
                }
                if self.take() != ")" {
                    return Err("Expected ')' after arguments.".into());
                }
                let valid = match token.as_str() {
                    "min" | "max" => !args.is_empty(),
                    "piecewise" => args.len() >= 3 && args.len() % 2 == 1,
                    "pow" | "power" => args.len() == 2,
                    "exp" | "ln" | "log" | "log10" | "sqrt" | "abs" | "sin" | "cos" | "tan"
                    | "floor" | "ceil" | "ceiling" => args.len() == 1,
                    _ => return Err(format!("Unsupported function '{token}'.")),
                };
                if !valid {
                    return Err(format!("Wrong argument count for '{token}'."));
                }
                Expr::Call(token, args)
            } else {
                Expr::Symbol(token)
            }
        } else {
            return Err(format!("Expected expression, found '{token}'."));
        };
        loop {
            let op = self.peek();
            let (l, r) = match op {
                "||" => (1, 2),
                "&&" => (3, 4),
                "==" | "!=" => (5, 6),
                "<" | ">" | "<=" | ">=" => (7, 8),
                "+" | "-" => (9, 10),
                "*" | "/" => (11, 12),
                "^" => (13, 13),
                _ => break,
            };
            if l < min {
                break;
            }
            let op = self.take();
            left = Expr::Binary(op, Box::new(left), Box::new(self.expression(r, depth + 1)?));
        }
        Ok(left)
    }
}
