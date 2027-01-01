// SPDX-License-Identifier: AGPL-3.0-only
//! 轻量 Clausewitz 文本脚本解析器（仅用于白名单游戏数据文件）。

#[derive(Debug, Clone)]
pub enum CVal {
    Scalar(String),
    Block(Vec<(String, CVal)>),
}

impl CVal {
    pub fn as_scalar(&self) -> Option<&str> {
        match self {
            CVal::Scalar(s) => Some(s),
            _ => None,
        }
    }
    pub fn as_block(&self) -> Option<&[(String, CVal)]> {
        match self {
            CVal::Block(v) => Some(v),
            _ => None,
        }
    }
    pub fn as_f64(&self) -> Option<f64> {
        self.as_scalar().and_then(|s| s.parse::<f64>().ok())
    }
}

impl CVal {
    pub fn get(&self, key: &str) -> Option<&CVal> {
        self.as_block()?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
    }
}

pub fn block_get<'a>(block: &'a [(String, CVal)], key: &str) -> Option<&'a CVal> {
    block.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

pub fn block_get_f64(block: &[(String, CVal)], key: &str) -> Option<f64> {
    block_get(block, key).and_then(|v| v.as_f64())
}

pub fn block_get_str<'a>(block: &'a [(String, CVal)], key: &str) -> Option<&'a str> {
    block_get(block, key).and_then(|v| v.as_scalar())
}

struct Lexer<'a> {
    src: &'a [u8],
    pos: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Lex {
    Atom(String),
    LBrace,
    RBrace,
    Equals,
}

impl<'a> Lexer<'a> {
    fn new(s: &'a str) -> Self {
        Self {
            src: s.as_bytes(),
            pos: 0,
        }
    }

    fn skip_ws(&mut self) {
        loop {
            while self.pos < self.src.len() && self.src[self.pos].is_ascii_whitespace() {
                self.pos += 1;
            }
            if self.pos < self.src.len() && self.src[self.pos] == b'#' {
                while self.pos < self.src.len() && self.src[self.pos] != b'\n' {
                    self.pos += 1;
                }
                continue;
            }
            // 去掉 UTF-8 BOM
            if self.pos == 0 && self.src.starts_with(&[0xEF, 0xBB, 0xBF]) {
                self.pos = 3;
                continue;
            }
            break;
        }
    }

    fn next(&mut self) -> Option<Lex> {
        self.skip_ws();
        if self.pos >= self.src.len() {
            return None;
        }
        let c = self.src[self.pos];
        match c {
            b'{' => {
                self.pos += 1;
                return Some(Lex::LBrace);
            }
            b'}' => {
                self.pos += 1;
                return Some(Lex::RBrace);
            }
            b'=' => {
                self.pos += 1;
                return Some(Lex::Equals);
            }
            b'"' => {
                self.pos += 1;
                let mut out = Vec::new();
                while self.pos < self.src.len() {
                    let b = self.src[self.pos];
                    if b == b'\\' && self.pos + 1 < self.src.len() {
                        out.push(self.src[self.pos + 1]);
                        self.pos += 2;
                        continue;
                    }
                    if b == b'"' {
                        self.pos += 1;
                        break;
                    }
                    out.push(b);
                    self.pos += 1;
                }
                return Some(Lex::Atom(String::from_utf8_lossy(&out).into_owned()));
            }
            b'<' | b'>' | b'!' => {
                // 比较运算符：吞掉后续 '='，作为无意义分隔符
                self.pos += 1;
                if self.pos < self.src.len() && self.src[self.pos] == b'=' {
                    self.pos += 1;
                }
                return self.next();
            }
            _ => {}
        }
        let start = self.pos;
        while self.pos < self.src.len() {
            let b = self.src[self.pos];
            if b.is_ascii_whitespace() || matches!(b, b'{' | b'}' | b'=' | b'#' | b'"') {
                break;
            }
            self.pos += 1;
        }
        let atom = String::from_utf8_lossy(&self.src[start..self.pos]).into_owned();
        Some(Lex::Atom(atom))
    }
}

struct Parser<'a> {
    lex: Lexer<'a>,
    look: Option<Lex>,
    tokens: usize,
}

const MAX_TOKENS: usize = 4_000_000;

impl<'a> Parser<'a> {
    fn peek(&mut self) -> Option<&Lex> {
        if self.look.is_none() {
            self.look = self.lex.next();
        }
        self.look.as_ref()
    }
    fn bump(&mut self) -> Option<Lex> {
        let v = match self.look.take() {
            Some(v) => Some(v),
            None => self.lex.next(),
        };
        if v.is_some() {
            self.tokens += 1;
        }
        v
    }

    fn parse_block(&mut self, top: bool) -> Vec<(String, CVal)> {
        let mut items: Vec<(String, CVal)> = Vec::new();
        loop {
            if self.tokens > MAX_TOKENS {
                break;
            }
            match self.peek() {
                None => break,
                Some(Lex::RBrace) => {
                    if top {
                        self.bump();
                        continue;
                    }
                    break;
                }
                Some(Lex::LBrace) => {
                    // 匿名子块（位置列表等）：跳过
                    self.bump();
                    let _ = self.parse_block(false);
                    self.bump();
                }
                Some(_) => {
                    let Some(Lex::Atom(key)) = self.bump() else {
                        continue;
                    };
                    match self.peek() {
                        Some(Lex::Equals) => {
                            self.bump();
                            match self.bump() {
                                Some(Lex::LBrace) => {
                                    let block = self.parse_block(false);
                                    // 消费闭括号
                                    if matches!(self.look, Some(Lex::RBrace)) {
                                        self.look = None;
                                    } else {
                                        self.bump();
                                    }
                                    items.push((key, CVal::Block(block)));
                                }
                                Some(Lex::Atom(v)) => items.push((key, CVal::Scalar(v))),
                                _ => items.push((key, CVal::Scalar(String::new()))),
                            }
                        }
                        _ => {
                            // 位置值（无 `=`），忽略
                        }
                    }
                }
            }
        }
        items
    }
}

/// 解析整个脚本文件，返回顶层键值块列表。
pub fn parse_script(text: &str) -> Vec<(String, CVal)> {
    let mut p = Parser {
        lex: Lexer::new(text),
        look: None,
        tokens: 0,
    };
    let mut result: Vec<(String, CVal)> = Vec::new();
    // 顶层：遇到 `key = value` 收集；若文件被 `equipments = { ... }` 包裹则展开。
    loop {
        if p.tokens > MAX_TOKENS {
            break;
        }
        match p.bump() {
            None => break,
            Some(Lex::RBrace) | Some(Lex::LBrace) | Some(Lex::Equals) => continue,
            Some(Lex::Atom(key)) => {
                if !matches!(p.peek(), Some(Lex::Equals)) {
                    continue;
                }
                p.bump();
                match p.bump() {
                    Some(Lex::LBrace) => {
                        let block = p.parse_block(false);
                        if matches!(p.look, Some(Lex::RBrace)) {
                            p.look = None;
                        } else {
                            p.bump();
                        }
                        result.push((key, CVal::Block(block)));
                    }
                    Some(Lex::Atom(v)) => result.push((key, CVal::Scalar(v))),
                    _ => result.push((key, CVal::Scalar(String::new()))),
                }
            }
        }
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_basic() {
        let tree = parse_script(
            r#"
            # comment
            foo = {
                a = 1
                b = { c = 2.5 d = "x y" }
                list = { 1 2 3 }
            }
            "#,
        );
        assert_eq!(tree.len(), 1);
        let foo = tree[0].1.as_block().unwrap();
        assert_eq!(block_get_f64(foo, "a"), Some(1.0));
        let b = block_get(foo, "b").unwrap().as_block().unwrap();
        assert_eq!(block_get_f64(b, "c"), Some(2.5));
        assert_eq!(block_get_str(b, "d"), Some("x y"));
    }
}
