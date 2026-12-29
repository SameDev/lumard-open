use async_trait::async_trait;
use lumard_language::{tr, trf};
use serde_json::{json, Value};

use crate::tool_sdk::{ContentTrust, LumardTool, RiskLevel, ToolContext, ToolOutcome};

const MAX_EXPRESSION_CHARS: usize = 256;
const MAX_PLOT_POINTS: usize = 201;

pub struct MathCalculateTool;
pub struct MathPlotTool;

#[async_trait]
impl LumardTool for MathCalculateTool {
    fn name(&self) -> &'static str {
        "math.calculate"
    }

    fn description(&self) -> &'static str {
        tr("Calcula uma expressão localmente. Aceita +, -, *, /, %, potências, parênteses, pi, e, sqrt, sin, cos, tan, ln, log base 10, abs e exp. Trigonometria usa radianos. Decimais usam ponto.", "Calculates an expression locally. Accepts +, -, *, /, %, powers, parentheses, pi, e, sqrt, sin, cos, tan, ln, log base 10, abs and exp. Trigonometry uses radians. Decimals use a point.")
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn timeout_ms(&self) -> u64 {
        100
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": { "expression": { "type": "string", "minLength": 1, "maxLength": MAX_EXPRESSION_CHARS } },
            "required": ["expression"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Some(expression) = input.get("expression").and_then(Value::as_str) else {
            return invalid(tr(
                "Informe a expressão matemática.",
                "Give the math expression.",
            ));
        };
        match evaluate(expression, None) {
            Ok(value) => ToolOutcome::ok(
                json!({ "expression": expression, "value": value }),
                trf!(
                    "Expressão calculada: {value}",
                    "Expression calculated: {value}"
                ),
            ),
            Err(error) => invalid(&error),
        }
    }
}

#[async_trait]
impl LumardTool for MathPlotTool {
    fn name(&self) -> &'static str {
        "math.plot"
    }

    fn description(&self) -> &'static str {
        tr("Amostra uma função f(x) em um intervalo para construir um gráfico. Aceita as operações e funções de math.calculate, mais a variável x. Pontos fora do domínio ficam como null.", "Samples a function f(x) over an interval to build a graph. Accepts the operations and functions of math.calculate, plus the variable x. Points outside the domain are null.")
    }

    fn risk(&self) -> RiskLevel {
        RiskLevel::Read
    }

    fn output_trust(&self) -> ContentTrust {
        ContentTrust::Local
    }

    fn timeout_ms(&self) -> u64 {
        500
    }

    fn parameters(&self) -> Value {
        json!({
            "type": "object",
            "properties": {
                "expression": { "type": "string", "minLength": 1, "maxLength": MAX_EXPRESSION_CHARS },
                "xMin": { "type": "number" },
                "xMax": { "type": "number" },
                "points": { "type": "integer", "minimum": 3, "maximum": MAX_PLOT_POINTS }
            },
            "required": ["expression", "xMin", "xMax"],
            "additionalProperties": false
        })
    }

    async fn execute(&self, _ctx: &ToolContext, input: Value) -> ToolOutcome {
        let Some(expression) = input.get("expression").and_then(Value::as_str) else {
            return invalid(tr("Informe a expressão f(x).", "Give the expression f(x)."));
        };
        let (Some(x_min), Some(x_max)) = (
            input.get("xMin").and_then(Value::as_f64),
            input.get("xMax").and_then(Value::as_f64),
        ) else {
            return invalid(tr(
                "Informe os limites numéricos xMin e xMax.",
                "Give the numeric limits xMin and xMax.",
            ));
        };
        let point_count = input.get("points").and_then(Value::as_u64).unwrap_or(61) as usize;
        if !x_min.is_finite()
            || !x_max.is_finite()
            || x_min >= x_max
            || !(x_max - x_min).is_finite()
            || !(3..=MAX_PLOT_POINTS).contains(&point_count)
        {
            return invalid(tr(
                "O intervalo precisa ser finito e crescente, com 3 a 201 pontos.",
                "The interval must be finite and increasing, with 3 to 201 points.",
            ));
        }
        let step = (x_max - x_min) / (point_count - 1) as f64;
        let points = (0..point_count)
            .map(|index| {
                let x = x_min + step * index as f64;
                let y = evaluate(expression, Some(x)).ok();
                json!({ "x": x, "y": y })
            })
            .collect::<Vec<_>>();
        if points.iter().all(|point| point["y"].is_null()) {
            return invalid(tr(
                "A expressão não produziu valores válidos nesse intervalo.",
                "The expression produced no valid values in that interval.",
            ));
        }
        ToolOutcome::ok(
            json!({
                "expression": expression,
                "xMin": x_min,
                "xMax": x_max,
                "points": points,
            }),
            trf!(
                "Amostrei {point_count} pontos de f(x) = {expression}",
                "I sampled {point_count} points of f(x) = {expression}"
            ),
        )
    }
}

fn invalid(message: &str) -> ToolOutcome {
    ToolOutcome::err(
        "INVALID_MATH_INPUT",
        message,
        tr(
            "Não consegui calcular essa expressão",
            "I could not calculate that expression",
        ),
    )
}

fn evaluate(expression: &str, x: Option<f64>) -> Result<f64, String> {
    if expression.trim().is_empty() || expression.chars().count() > MAX_EXPRESSION_CHARS {
        return Err(trf!(
            "A expressão deve ter entre 1 e {MAX_EXPRESSION_CHARS} caracteres.",
            "The expression must have between 1 and {MAX_EXPRESSION_CHARS} characters."
        ));
    }
    let mut parser = Parser::new(expression, x);
    let value = parser.expression()?;
    parser.whitespace();
    if parser.peek().is_some() {
        return Err(tr(
            "Há texto inesperado depois da expressão.",
            "There is unexpected text after the expression.",
        )
        .into());
    }
    if value.is_finite() {
        Ok(value)
    } else {
        Err(tr(
            "O resultado não é um número finito nesse domínio.",
            "The result is not a finite number in this domain.",
        )
        .into())
    }
}

struct Parser<'a> {
    chars: std::iter::Peekable<std::str::Chars<'a>>,
    x: Option<f64>,
}

impl<'a> Parser<'a> {
    fn new(expression: &'a str, x: Option<f64>) -> Self {
        Self {
            chars: expression.chars().peekable(),
            x,
        }
    }

    fn peek(&mut self) -> Option<char> {
        self.whitespace();
        self.chars.peek().copied().map(normalize_operator)
    }

    fn next(&mut self) -> Option<char> {
        self.whitespace();
        self.chars.next().map(normalize_operator)
    }

    fn whitespace(&mut self) {
        while self
            .chars
            .peek()
            .is_some_and(|character| character.is_whitespace())
        {
            self.chars.next();
        }
    }

    fn expression(&mut self) -> Result<f64, String> {
        let mut value = self.term()?;
        loop {
            match self.peek() {
                Some('+') => {
                    self.next();
                    value += self.term()?;
                }
                Some('-') => {
                    self.next();
                    value -= self.term()?;
                }
                _ => return Ok(value),
            }
        }
    }

    fn term(&mut self) -> Result<f64, String> {
        let mut value = self.unary()?;
        loop {
            match self.peek() {
                Some('*') => {
                    self.next();
                    value *= self.unary()?;
                }
                Some('/') => {
                    self.next();
                    let divisor = self.unary()?;
                    if divisor == 0.0 {
                        return Err(tr(
                            "Divisão por zero não está definida.",
                            "Division by zero is undefined.",
                        )
                        .into());
                    }
                    value /= divisor;
                }
                Some('%') => {
                    self.next();
                    let divisor = self.unary()?;
                    if divisor == 0.0 {
                        return Err(tr(
                            "Resto por zero não está definido.",
                            "Remainder by zero is undefined.",
                        )
                        .into());
                    }
                    value %= divisor;
                }
                _ => return Ok(value),
            }
        }
    }

    fn unary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some('+') => {
                self.next();
                self.unary()
            }
            Some('-') => {
                self.next();
                Ok(-self.unary()?)
            }
            _ => self.power(),
        }
    }

    fn power(&mut self) -> Result<f64, String> {
        let base = self.primary()?;
        if self.peek() == Some('^') {
            self.next();
            Ok(base.powf(self.unary()?))
        } else {
            Ok(base)
        }
    }

    fn primary(&mut self) -> Result<f64, String> {
        match self.peek() {
            Some('(') => {
                self.next();
                let value = self.expression()?;
                if self.next() != Some(')') {
                    return Err(tr(
                        "Falta fechar um parêntese.",
                        "A closing parenthesis is missing.",
                    )
                    .into());
                }
                Ok(value)
            }
            Some(character) if character.is_ascii_digit() || character == '.' => self.number(),
            Some(character) if character.is_ascii_alphabetic() => self.identifier(),
            Some(_) => Err(tr(
                "Use números, operadores e parênteses reconhecidos.",
                "Use recognized numbers, operators and parentheses.",
            )
            .into()),
            None => Err(tr(
                "A expressão terminou antes de produzir um valor.",
                "The expression ended before producing a value.",
            )
            .into()),
        }
    }

    fn number(&mut self) -> Result<f64, String> {
        let mut number = String::new();
        while self
            .chars
            .peek()
            .is_some_and(|character| character.is_ascii_digit() || *character == '.')
        {
            number.push(self.chars.next().expect("peeked a character"));
        }
        number
            .parse::<f64>()
            .map_err(|_| tr("Número decimal inválido.", "Invalid decimal number.").into())
    }

    fn identifier(&mut self) -> Result<f64, String> {
        let mut name = String::new();
        while self
            .chars
            .peek()
            .is_some_and(|character| character.is_ascii_alphabetic())
        {
            name.push(
                self.chars
                    .next()
                    .expect("peeked a character")
                    .to_ascii_lowercase(),
            );
        }
        if name == "x" {
            return self.x.ok_or_else(|| {
                tr(
                    "A variável x só é aceita ao desenhar uma função.",
                    "The variable x is only accepted when drawing a function.",
                )
                .into()
            });
        }
        if name == "pi" {
            return Ok(std::f64::consts::PI);
        }
        if name == "e" {
            return Ok(std::f64::consts::E);
        }
        if self.next() != Some('(') {
            return Err(trf!(
                "Função desconhecida ou sem parênteses: {name}.",
                "Unknown function or missing parentheses: {name}."
            ));
        }
        let argument = self.expression()?;
        if self.next() != Some(')') {
            return Err(tr(
                "Falta fechar os parênteses da função.",
                "The function's closing parenthesis is missing.",
            )
            .into());
        }
        match name.as_str() {
            "sqrt" if argument >= 0.0 => Ok(argument.sqrt()),
            "sqrt" => Err(tr(
                "Raiz quadrada real exige argumento não negativo.",
                "A real square root requires a non-negative argument.",
            )
            .into()),
            "sin" => Ok(argument.sin()),
            "cos" => Ok(argument.cos()),
            "tan" => Ok(argument.tan()),
            "ln" if argument > 0.0 => Ok(argument.ln()),
            "log" if argument > 0.0 => Ok(argument.log10()),
            "ln" | "log" => Err(tr(
                "Logaritmo real exige argumento positivo.",
                "A real logarithm requires a positive argument.",
            )
            .into()),
            "abs" => Ok(argument.abs()),
            "exp" => Ok(argument.exp()),
            _ => Err(trf!(
                "Função não suportada: {name}.",
                "Unsupported function: {name}."
            )),
        }
    }
}

fn normalize_operator(character: char) -> char {
    match character {
        '×' | '·' => '*',
        '÷' => '/',
        '−' => '-',
        other => other,
    }
}
