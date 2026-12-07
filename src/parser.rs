//! Recursive-descent parser: tokens → AST.
//!
//! Operator precedence, lowest first:
//!
//! | level      | operators                         |
//! |------------|-----------------------------------|
//! | assignment | `=` `+=` `-=` `*=` `/=` (right)   |
//! | or         | `немесе` `\|\|`                   |
//! | and        | `және` `&&`                       |
//! | equality   | `==` `!=`                         |
//! | comparison | `<` `<=` `>` `>=`                 |
//! | range      | `..`                              |
//! | term       | `+` `-`                           |
//! | factor     | `*` `/` `%`                       |
//! | unary      | `-` `!` `емес`                    |
//! | postfix    | call `()`, field `.`, index `[]`  |

use std::mem::discriminant;
use std::rc::Rc;

use crate::ast::*;
use crate::error::KzaError;
use crate::token::{Span, Token, TokenKind};

type Result<T> = std::result::Result<T, KzaError>;

pub struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    fn_depth: usize,
    loop_depth: usize,
    class_depth: usize,
}

impl Parser {
    /// `tokens` must end with an `Eof` token (as produced by the lexer).
    pub fn new(tokens: Vec<Token>) -> Self {
        Parser {
            tokens,
            pos: 0,
            fn_depth: 0,
            loop_depth: 0,
            class_depth: 0,
        }
    }

    pub fn parse_program(&mut self) -> Result<Program> {
        let mut program = Vec::new();
        while !self.check(&TokenKind::Eof) {
            program.push(self.statement()?);
        }
        Ok(program)
    }

    // ---------------------------------------------------------------- helpers

    fn peek(&self) -> &Token {
        &self.tokens[self.pos]
    }

    fn previous(&self) -> &Token {
        &self.tokens[self.pos.saturating_sub(1)]
    }

    fn advance(&mut self) -> Token {
        let token = self.tokens[self.pos].clone();
        if token.kind != TokenKind::Eof {
            self.pos += 1;
        }
        token
    }

    /// Compares only the token kind, ignoring any payload.
    fn check(&self, kind: &TokenKind) -> bool {
        discriminant(&self.peek().kind) == discriminant(kind)
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.advance();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, kind: &TokenKind, what: &str) -> Result<Token> {
        if self.check(kind) {
            Ok(self.advance())
        } else {
            Err(self.expected(what))
        }
    }

    fn expected(&self, what: &str) -> KzaError {
        let token = self.peek();
        KzaError::syntax(
            format!("{what} күтілді, бірақ {} табылды", token.kind),
            token.span,
        )
    }

    /// A missing `;` is reported right after the previous token, not at the start of the next line.
    fn expect_semicolon(&mut self) -> Result<()> {
        if self.eat(&TokenKind::Semicolon) {
            Ok(())
        } else {
            Err(KzaError::syntax("';' күтілді", self.previous().end))
        }
    }

    fn identifier(&mut self, what: &str) -> Result<(String, Span)> {
        if let TokenKind::Ident(name) = &self.peek().kind {
            let name = name.clone();
            let span = self.advance().span;
            Ok((name, span))
        } else {
            Err(self.expected(what))
        }
    }

    /// Parses a type: `бүтін`, `Адам`, `бос`, `тізім<T>` or `функция(T1, T2): R`.
    fn parse_type(&mut self) -> Result<Type> {
        match &self.peek().kind {
            TokenKind::Ident(name) if name == Type::LIST_NAME => {
                let span = self.advance().span;
                if !self.eat(&TokenKind::Lt) {
                    return Err(KzaError::syntax(
                        "тізім элементтерінің түрін көрсетіңіз, мысалы: тізім<бүтін>",
                        span,
                    ));
                }
                let elem = self.parse_type()?;
                self.expect_closing_angle()?;
                Ok(Type::List(Box::new(elem)))
            }
            TokenKind::Ident(name) => {
                let ty = Type::from_name(name);
                self.advance();
                Ok(ty)
            }
            TokenKind::Null => {
                self.advance();
                Ok(Type::Void)
            }
            TokenKind::Fn => {
                self.advance();
                self.expect(&TokenKind::LParen, "'('")?;
                let mut params = Vec::new();
                while !self.check(&TokenKind::RParen) {
                    params.push(self.parse_type()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RParen, "')'")?;
                let ret = if self.eat(&TokenKind::Colon) {
                    Some(Box::new(self.parse_type()?))
                } else {
                    None
                };
                Ok(Type::Function { params, ret })
            }
            _ => Err(self.expected("түр атауы")),
        }
    }

    /// Consumes the `>` that closes `тізім<...>`. In `тізім<бүтін>= []` the lexer produced
    /// `>=`; the `>` is taken and the token becomes `=`.
    fn expect_closing_angle(&mut self) -> Result<()> {
        if self.check(&TokenKind::GtEq) {
            let token = &mut self.tokens[self.pos];
            token.kind = TokenKind::Assign;
            token.span.col += 1;
            return Ok(());
        }
        self.expect(&TokenKind::Gt, "'>'")?;
        Ok(())
    }

    // ------------------------------------------------------------- statements

    fn statement(&mut self) -> Result<Stmt> {
        use TokenKind as T;
        let span = self.peek().span;
        let kind = match self.peek().kind {
            T::Let => return self.var_decl(true),
            T::Const => return self.var_decl(false),
            T::Fn => {
                self.advance();
                let (name, name_span) = self.identifier("функция атауы")?;
                StmtKind::Function(Rc::new(self.function_rest(name, name_span)?))
            }
            T::Class => return self.class_decl(),
            T::Return => {
                self.advance();
                if self.fn_depth == 0 {
                    return Err(KzaError::syntax(
                        "'қайтар' тек функция ішінде қолданылады",
                        span,
                    ));
                }
                let value = if self.check(&T::Semicolon) {
                    None
                } else {
                    Some(self.expression()?)
                };
                self.expect_semicolon()?;
                StmtKind::Return(value)
            }
            T::If => return self.if_stmt(),
            T::While => {
                self.advance();
                let cond = self.expression()?;
                let body = self.loop_body()?;
                StmtKind::While { cond, body }
            }
            T::For => {
                self.advance();
                let parens = self.eat(&T::LParen);
                let (var, _) = self.identifier("цикл айнымалысының атауы")?;
                self.expect(&T::In, "'ішінде'")?;
                let iterable = self.expression()?;
                if parens {
                    self.expect(&T::RParen, "')'")?;
                }
                let body = self.loop_body()?;
                StmtKind::For {
                    var,
                    iterable,
                    body,
                }
            }
            T::Break | T::Continue => {
                let token = self.advance();
                if self.loop_depth == 0 {
                    return Err(KzaError::syntax(
                        format!("{} тек цикл ішінде қолданылады", token.kind),
                        span,
                    ));
                }
                self.expect_semicolon()?;
                if token.kind == T::Break {
                    StmtKind::Break
                } else {
                    StmtKind::Continue
                }
            }
            T::LBrace => StmtKind::Block(self.block()?),
            _ => {
                let expr = self.expression()?;
                self.expect_semicolon()?;
                StmtKind::Expr(expr)
            }
        };
        Ok(Stmt { kind, span })
    }

    fn var_decl(&mut self, mutable: bool) -> Result<Stmt> {
        let keyword = self.advance();
        let (name, name_span) = self.identifier("айнымалы атауы")?;
        let ty = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };
        let init = if self.eat(&TokenKind::Assign) {
            Some(self.expression()?)
        } else {
            None
        };
        if init.is_none() {
            if !mutable {
                return Err(KzaError::syntax(
                    format!("'{name}' тұрақтысына мән берілуі керек"),
                    name_span,
                ));
            }
            if ty.is_none() {
                return Err(KzaError::syntax(
                    format!("'{name}' айнымалысының түрі немесе бастапқы мәні көрсетілуі керек"),
                    name_span,
                ));
            }
        }
        self.expect_semicolon()?;
        Ok(Stmt {
            kind: StmtKind::Var {
                name,
                ty,
                init,
                mutable,
            },
            span: keyword.span,
        })
    }

    /// Parses `(params): ret { body }` — everything after the function name.
    fn function_rest(&mut self, name: String, span: Span) -> Result<FnDecl> {
        self.expect(&TokenKind::LParen, "'('")?;
        let mut params: Vec<Param> = Vec::new();
        while !self.check(&TokenKind::RParen) {
            let (param_name, param_span) = self.identifier("параметр атауы")?;
            if params.iter().any(|p| p.name == param_name) {
                return Err(KzaError::syntax(
                    format!("'{param_name}' параметрі қайталанады"),
                    param_span,
                ));
            }
            self.expect(&TokenKind::Colon, "параметр түрі (':')")?;
            let ty = self.parse_type()?;
            params.push(Param {
                name: param_name,
                ty,
                span: param_span,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')'")?;
        let ret = if self.eat(&TokenKind::Colon) {
            Some(self.parse_type()?)
        } else {
            None
        };

        // `тоқта` inside a function must not refer to a loop outside of it.
        let saved_loop_depth = std::mem::replace(&mut self.loop_depth, 0);
        self.fn_depth += 1;
        let body = self.block();
        self.fn_depth -= 1;
        self.loop_depth = saved_loop_depth;

        Ok(FnDecl {
            name,
            params,
            ret,
            body: body?,
            span,
        })
    }

    fn class_decl(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let (name, _) = self.identifier("сынып атауы")?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut fields: Vec<Field> = Vec::new();
        let mut methods: Vec<Rc<FnDecl>> = Vec::new();
        let mut constructor = None;

        self.class_depth += 1;
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            let member_span = self.peek().span;
            if self.eat(&TokenKind::Constructor) {
                if constructor.is_some() {
                    return Err(KzaError::syntax(
                        "сыныпта тек бір конструктор болуы мүмкін",
                        member_span,
                    ));
                }
                let decl = self.function_rest("конструктор".to_string(), member_span)?;
                if decl.ret.is_some() {
                    return Err(KzaError::syntax(
                        "конструктордың қайтару түрі болмайды",
                        member_span,
                    ));
                }
                constructor = Some(Rc::new(decl));
                continue;
            }

            // Methods may optionally be written with the `функция` keyword.
            let has_fn_keyword = self.eat(&TokenKind::Fn);
            let (member, span) = self.identifier("өріс немесе әдіс атауы")?;
            let taken =
                fields.iter().any(|f| f.name == member) || methods.iter().any(|m| m.name == member);
            if taken {
                return Err(KzaError::syntax(
                    format!("'{member}' мүшесі '{name}' сыныбында қайталанады"),
                    span,
                ));
            }

            if self.check(&TokenKind::LParen) || has_fn_keyword {
                methods.push(Rc::new(self.function_rest(member, span)?));
            } else {
                self.expect(
                    &TokenKind::Colon,
                    "өріс түрі (':') немесе әдіс параметрлері ('(')",
                )?;
                let ty = self.parse_type()?;
                let default = if self.eat(&TokenKind::Assign) {
                    Some(self.expression()?)
                } else {
                    None
                };
                self.expect_semicolon()?;
                fields.push(Field {
                    name: member,
                    ty,
                    default,
                    span,
                });
            }
        }
        self.class_depth -= 1;
        self.expect(&TokenKind::RBrace, "'}'")?;

        Ok(Stmt {
            kind: StmtKind::Class(Rc::new(ClassDecl {
                name,
                fields,
                constructor,
                methods,
                span: keyword.span,
            })),
            span: keyword.span,
        })
    }

    fn if_stmt(&mut self) -> Result<Stmt> {
        let keyword = self.advance();
        let cond = self.expression()?;
        let then_branch = self.block()?;
        let else_branch = if self.eat(&TokenKind::Else) {
            if self.check(&TokenKind::If) {
                Some(vec![self.if_stmt()?])
            } else {
                Some(self.block()?)
            }
        } else {
            None
        };
        Ok(Stmt {
            kind: StmtKind::If {
                cond,
                then_branch,
                else_branch,
            },
            span: keyword.span,
        })
    }

    fn loop_body(&mut self) -> Result<Vec<Stmt>> {
        self.loop_depth += 1;
        let body = self.block();
        self.loop_depth -= 1;
        body
    }

    fn block(&mut self) -> Result<Vec<Stmt>> {
        let open = self.expect(&TokenKind::LBrace, "'{'")?;
        let mut stmts = Vec::new();
        while !self.check(&TokenKind::RBrace) {
            if self.check(&TokenKind::Eof) {
                return Err(KzaError::syntax("блок жабылмаған: '}' күтілді", open.span));
            }
            stmts.push(self.statement()?);
        }
        self.advance();
        Ok(stmts)
    }

    // ------------------------------------------------------------ expressions

    pub fn expression(&mut self) -> Result<Expr> {
        self.assignment()
    }

    fn assignment(&mut self) -> Result<Expr> {
        let target = self.or()?;
        let op = match self.peek().kind {
            TokenKind::Assign => None,
            TokenKind::PlusAssign => Some(BinaryOp::Add),
            TokenKind::MinusAssign => Some(BinaryOp::Sub),
            TokenKind::StarAssign => Some(BinaryOp::Mul),
            TokenKind::SlashAssign => Some(BinaryOp::Div),
            _ => return Ok(target),
        };
        let op_token = self.advance();
        if !matches!(
            target.kind,
            ExprKind::Ident(_) | ExprKind::Get { .. } | ExprKind::Index { .. }
        ) {
            return Err(KzaError::syntax(
                "бұл өрнекке мән меншіктеуге болмайды",
                target.span,
            ));
        }
        let value = self.assignment()?;
        Ok(Expr {
            kind: ExprKind::Assign {
                target: Box::new(target),
                op,
                value: Box::new(value),
            },
            span: op_token.span,
        })
    }

    fn or(&mut self) -> Result<Expr> {
        let mut left = self.and()?;
        while self.check(&TokenKind::Or) || self.check(&TokenKind::OrOr) {
            let span = self.advance().span;
            let right = self.and()?;
            left = logical(LogicalOp::Or, left, right, span);
        }
        Ok(left)
    }

    fn and(&mut self) -> Result<Expr> {
        let mut left = self.equality()?;
        while self.check(&TokenKind::And) || self.check(&TokenKind::AndAnd) {
            let span = self.advance().span;
            let right = self.equality()?;
            left = logical(LogicalOp::And, left, right, span);
        }
        Ok(left)
    }

    fn equality(&mut self) -> Result<Expr> {
        let mut left = self.comparison()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::BangEq => BinaryOp::NotEq,
                _ => return Ok(left),
            };
            let span = self.advance().span;
            let right = self.comparison()?;
            left = binary(op, left, right, span);
        }
    }

    fn comparison(&mut self) -> Result<Expr> {
        let mut left = self.range()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::LtEq => BinaryOp::LtEq,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::GtEq => BinaryOp::GtEq,
                _ => return Ok(left),
            };
            let span = self.advance().span;
            let right = self.range()?;
            left = binary(op, left, right, span);
        }
    }

    fn range(&mut self) -> Result<Expr> {
        let start = self.term()?;
        if !self.check(&TokenKind::DotDot) {
            return Ok(start);
        }
        let span = self.advance().span;
        let end = self.term()?;
        Ok(Expr {
            kind: ExprKind::Range {
                start: Box::new(start),
                end: Box::new(end),
            },
            span,
        })
    }

    fn term(&mut self) -> Result<Expr> {
        let mut left = self.factor()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => return Ok(left),
            };
            let span = self.advance().span;
            let right = self.factor()?;
            left = binary(op, left, right, span);
        }
    }

    fn factor(&mut self) -> Result<Expr> {
        let mut left = self.unary()?;
        loop {
            let op = match self.peek().kind {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                TokenKind::Percent => BinaryOp::Rem,
                _ => return Ok(left),
            };
            let span = self.advance().span;
            let right = self.unary()?;
            left = binary(op, left, right, span);
        }
    }

    fn unary(&mut self) -> Result<Expr> {
        let op = match self.peek().kind {
            TokenKind::Minus => UnaryOp::Neg,
            TokenKind::Bang | TokenKind::Not => UnaryOp::Not,
            _ => return self.postfix(),
        };
        let span = self.advance().span;
        let operand = self.unary()?;
        Ok(Expr {
            kind: ExprKind::Unary {
                op,
                operand: Box::new(operand),
            },
            span,
        })
    }

    fn postfix(&mut self) -> Result<Expr> {
        let mut expr = self.primary()?;
        loop {
            if self.eat(&TokenKind::LParen) {
                let args = self.arguments(&TokenKind::RParen, "')'")?;
                let span = expr.span;
                expr = Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(expr),
                        args,
                    },
                    span,
                };
            } else if self.eat(&TokenKind::Dot) {
                let (name, span) = self.identifier("өріс немесе әдіс атауы")?;
                expr = Expr {
                    kind: ExprKind::Get {
                        object: Box::new(expr),
                        name,
                    },
                    span,
                };
            } else if self.check(&TokenKind::LBracket) {
                let span = self.advance().span;
                let index = self.expression()?;
                self.expect(&TokenKind::RBracket, "']'")?;
                expr = Expr {
                    kind: ExprKind::Index {
                        object: Box::new(expr),
                        index: Box::new(index),
                    },
                    span,
                };
            } else {
                return Ok(expr);
            }
        }
    }

    /// Comma-separated expressions up to `close`; a trailing comma is allowed.
    fn arguments(&mut self, close: &TokenKind, close_text: &str) -> Result<Vec<Expr>> {
        let mut args = Vec::new();
        while !self.check(close) {
            args.push(self.expression()?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(close, close_text)?;
        Ok(args)
    }

    fn primary(&mut self) -> Result<Expr> {
        use TokenKind as T;
        let token = self.peek().clone();
        let kind = match token.kind {
            T::Int(v) => ExprKind::Int(v),
            T::Float(v) => ExprKind::Float(v),
            T::Str(s) => ExprKind::Str(s),
            T::True => ExprKind::Bool(true),
            T::False => ExprKind::Bool(false),
            T::Null => ExprKind::Null,
            T::Ident(name) => ExprKind::Ident(name),
            T::This => {
                if self.class_depth == 0 {
                    return Err(KzaError::syntax(
                        "'бұл' тек сынып ішінде қолданылады",
                        token.span,
                    ));
                }
                ExprKind::This
            }
            T::LParen => {
                self.advance();
                let expr = self.expression()?;
                self.expect(&T::RParen, "')'")?;
                return Ok(expr);
            }
            T::LBracket => {
                self.advance();
                let items = self.arguments(&T::RBracket, "']'")?;
                return Ok(Expr {
                    kind: ExprKind::List(items),
                    span: token.span,
                });
            }
            T::New => {
                self.advance();
                let (class, _) = self.identifier("сынып атауы")?;
                self.expect(&T::LParen, "'('")?;
                let args = self.arguments(&T::RParen, "')'")?;
                return Ok(Expr {
                    kind: ExprKind::New { class, args },
                    span: token.span,
                });
            }
            _ => return Err(self.expected("өрнек")),
        };
        self.advance();
        Ok(Expr {
            kind,
            span: token.span,
        })
    }
}

fn binary(op: BinaryOp, left: Expr, right: Expr, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Binary {
            op,
            left: Box::new(left),
            right: Box::new(right),
        },
        span,
    }
}

fn logical(op: LogicalOp, left: Expr, right: Expr, span: Span) -> Expr {
    Expr {
        kind: ExprKind::Logical {
            op,
            left: Box::new(left),
            right: Box::new(right),
        },
        span,
    }
}
