use crate::gex::simple_machines::{
    digit_char_machine, machine_for, machine_for_character, manual_character_class_machine,
    whitespace_char_machine, wildcard_machine, word_char_machine,
};
use crate::gex::GexMachine;
use crate::railroad::{Ast, AstNode, SyntaxError};
use crate::tokenize::{tokenize, CharacterClassType, LiteralType, QuantifierType, TokenizeError};
use std::io;

use std::error;
use std::fmt;

type Result<T> = std::result::Result<T, CompilerError>;

#[derive(Debug, Clone)]
pub enum CompilerError {
    LexicalError(TokenizeError),
    SyntaxError(SyntaxError),
    MissingOperand(String),
    Catastrophic(String),
}

impl error::Error for CompilerError {}

impl fmt::Display for CompilerError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            CompilerError::LexicalError(terror) => write!(f, "Invalid Token: {}", terror),
            CompilerError::SyntaxError(serror) => write!(f, "Invalid Syntax: {}", serror),
            CompilerError::MissingOperand(msg) => write!(f, "Operand Missing: {}", msg),
            CompilerError::Catastrophic(msg) => write!(f, "Catastrophic Error: {}", msg),
        }
    }
}

impl From<CompilerError> for io::Error {
    fn from(err: CompilerError) -> io::Error {
        io::Error::new(io::ErrorKind::Other, err)
    }
}

fn get_operand(info: &str, combination_stack: &mut Vec<GexMachine>) -> Result<GexMachine> {
    combination_stack
        .pop()
        .ok_or_else(|| CompilerError::MissingOperand(info.to_string()))
}

// NOTE: maybe it would have been easier to figure out token/astnode type layout by writing this
// first??
pub fn compile(input: &str) -> Result<GexMachine> {
    let tokens = tokenize(input).or_else(|err| Err(CompilerError::LexicalError(err)))?;
    // TODO: error handling

    let ast = Ast::from_tokens(tokens).or_else(|err| Err(CompilerError::SyntaxError(err)))?;

    let mut combination_stack: Vec<GexMachine> = Vec::with_capacity(2);

    for ast_node in ast.0.iter() {
        match ast_node {
            AstNode::Literal(ltype, token) => match ltype {
                LiteralType::Wildcard => combination_stack.push(wildcard_machine()),
                LiteralType::Character => combination_stack.push(machine_for(*token, input)),
                LiteralType::EscapedCharacter => {
                    let escaped = input[token.input_range()]
                        .chars()
                        .nth(1)
                        .expect("Unfinished escape sequence during compilation");
                    combination_stack.push(machine_for_character(escaped));
                }
                LiteralType::CharacterClass(class_type, positive) => {
                    let class_machine = match class_type {
                        CharacterClassType::Word => word_char_machine(*positive),
                        CharacterClassType::Digit => digit_char_machine(*positive),
                        CharacterClassType::Whitespace => whitespace_char_machine(*positive),
                        CharacterClassType::Manual => {
                            manual_character_class_machine(*positive, &input[token.input_range()])
                        }
                    };
                    combination_stack.push(class_machine);
                }
                // TODO: determine if this panic is necessary
                LiteralType::EmptyString => panic!("Empty string not implemented"),
            },
            AstNode::Quantifier(qtype, _) => match qtype {
                QuantifierType::ZeroOrMore => {
                    let operand = get_operand("'*' (zero or more)", &mut combination_stack)?;
                    combination_stack.push(operand.zero_or_more());
                }
                QuantifierType::OneOrMore => {
                    let operand = get_operand("'+' (one or more)", &mut combination_stack)?;
                    combination_stack.push(operand.one_or_more());
                }
                QuantifierType::ZeroOrOne => {
                    let operand = get_operand("'?' (zero or one)", &mut combination_stack)?;
                    combination_stack.push(operand.zero_or_one());
                }
                QuantifierType::Repetition(lower, upper) => {
                    let operand = get_operand(
                        // TODO: better error message not using debug formatter
                        format!("'repetition' (between {} and {:?} times)", lower, upper).as_str(),
                        &mut combination_stack,
                    )?;
                    combination_stack.push(operand.repeat(*lower, *upper));
                }
                QuantifierType::ExactRepetition(repeat) => {
                    let operand = get_operand(
                        format!("'repetition' (exactly {} times)", repeat).as_str(),
                        &mut combination_stack,
                    )?;
                    combination_stack.push(operand.repeat_exact(*repeat));
                }
            },
            AstNode::Cons(_, _) => {
                let right = get_operand("'cons' (right hand side)", &mut combination_stack)?;
                let left = get_operand("'cons' (left hand side)", &mut combination_stack)?;
                combination_stack.push(left.cons(right));
            }
            AstNode::Alternation(_, _) => {
                let right =
                    get_operand("'|' (alternation right hand side)", &mut combination_stack)?;
                let left = get_operand("'|' (alternation left hand side)", &mut combination_stack)?;
                combination_stack.push(left.or(right));
            }
            AstNode::Group(_) => {
                let operand = get_operand("'()' (grouping)", &mut combination_stack)?;
                combination_stack.push(operand.group());
            }
        }
    }
    combination_stack
        .pop()
        .ok_or_else(|| CompilerError::Catastrophic("No NFA created".to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::matcher::{Match, Matcher};
    use crate::{
        assert_capture_match, assert_captures, assert_full_match, assert_match, assert_no_match,
    };

    #[test]
    fn nfa() {
        assert_full_match!(r"abcd+(efg)|i", r"i");
    }

    #[test]
    fn exotic_cases() {
        assert_full_match!(r"ab\c.d+(efg)|i", r"abcxdddefg");
    }

    #[test]
    fn repetition() {
        assert_full_match!(r"a{3}", "aaa");
        assert_match!(r"a{3}", "aaaa", "aaa");
        assert_no_match!(r"a{3}", "aa");

        // TODO: more test cases here
        assert_full_match!(r"a{3,5}", "aaaa");

        // with weird spacing
        assert_full_match!(r"a{ 3 , 5 }", "aaaa");

        assert_no_match!(r"a{3,5}", "aa");
        assert_match!(r"a{3,5}", "aaaaaa", "aaaaa");

        // with no upper
        assert_full_match!(r"a{3,}", "aaaa");
        assert_full_match!(r"a{3,}", "aaaaaaaa");
        assert_full_match!(r"a{3,}", "aaaaaaaaaaa");
    }

    #[test]
    fn word_char_class() {
        assert_full_match!(r"\w", r"a");
        assert_full_match!(r"\w+", r"abfhkg10235_1204");

        assert_no_match!(r"\w", r"-");
        assert_no_match!(r"\w+", r"%^$//-");

        assert_full_match!(r"\W", r"&");
        assert_match!(r"\W+", r"%^$//_0-", r"%^$//");

        assert_no_match!(r"\W", r"a");
        assert_no_match!(r"\W+", r"abckjdjfk");
    }

    #[test]
    fn digit_char_class() {
        assert_full_match!(r"\d", r"0");
        assert_full_match!(r"\d+", r"1234567890");

        assert_no_match!(r"\d", r"^");
        assert_no_match!(r"\d+", r"abc(*");

        assert_full_match!(r"\D", r"a");
        assert_full_match!(r"\D+", r"cddfi*&^w");

        assert_no_match!(r"\D", r"1");
        assert_no_match!(r"\D+", r"12345");
    }

    #[test]
    fn whitespace_char_class() {
        assert_full_match!(r"\s", r" ");
        assert_full_match!(r"\s+", " \n");

        assert_no_match!(r"\s", r"d");
        assert_no_match!(r"\s+", r"abc(*");

        assert_full_match!(r"\S", r"d");
        assert_full_match!(r"\S+", r"cddfi*&^w");

        assert_no_match!(r"\S", "\n");
        assert_no_match!(r"\S+", "  \n  ");
    }

    #[test]
    fn basic_character_class() {
        assert_full_match!(r"[abc]", r"b");
        assert_full_match!(r"[a-z]", r"x");
        assert_full_match!(r"[a-zA-Z]", r"Y");

        assert_no_match!(r"[abc]", r"d");
        assert_no_match!(r"[a-z]", r"X");
        assert_no_match!(r"[a-zA-Z]", r"5");
    }

    #[test]
    fn basic_negative_character_class() {
        assert_full_match!(r"[^abc]", r"d");
        assert_full_match!(r"[^a-z]", r"A");
        assert_full_match!(r"[^a-zA-Z]", r"5");

        assert_no_match!(r"[^abc]", r"c");
        assert_no_match!(r"[^a-z]", r"a");
        assert_no_match!(r"[^a-zA-Z]", r"X");
    }

    #[test]
    fn quantified_character_class() {
        assert_full_match!(r"[abc]+", r"abcabccba");
        assert_full_match!(r"[^abc]+", r"def");
        assert_full_match!(r"[a-z]*", r"a");
        assert_full_match!(r"[^a-z]?", r"A");
        assert_full_match!(r"[a-zA-Z]+", r"abcdAXZ");
        assert_full_match!(r"[^a-zA-Z]*", r"52787&^%$");

        assert_no_match!(r"[abc]+", r"defdfk");
        assert_no_match!(r"[^abc]+", r"abc");
        assert_no_match!(r"[a-z]+", r"ABC");
        assert_no_match!(r"[^a-z]+", r"abc");
        assert_no_match!(r"[a-zA-Z]+", r"1203845");
        assert_no_match!(r"[^a-zA-Z]+", r"abcACCD");
    }

    #[test]
    fn wildcard_matches() {
        assert_match!(r".*d", "mod", "mod");
        assert_match!(r".*d", "my mod in rust", "my mod");
    }

    #[test]
    fn simple_capturing_group() {
        println!("{:?}", compile(r"(abc)").unwrap().captures(r"123abc456"));
        assert_captures!(r"(abc)", r"cdeabcdef", (0, 3, 6), (1, 3, 6));
    }

    #[test]
    fn simple_staggered_capturing_group() {
        assert_captures!(r"123(abc)", r"123abcdfdefg", (0, 0, 6), (1, 3, 6));
    }

    #[test]
    fn repeat_capturing_group() {
        assert_captures!(r"123(abc)*d", "123abcabcd", (0, 0, 10), (1, 6, 9));
        assert_captures!(r"123(abc)+d", "123abcabcd", (0, 0, 10), (1, 6, 9));
    }

    #[test]
    fn capturing_group() {
        assert_captures!(
            r"(abc)df(defg)(123)",
            r"abcdfdefg123",
            (0, 0, 12),
            (1, 0, 3),
            (2, 5, 9),
            (3, 9, 12)
        );
    }

    #[test]
    fn capturing_group_with_alternation1() {
        assert_captures!(
            r"(abc)df(defg)|(123)",
            r"abcdfdefg123",
            (0, 0, 9),
            (1, 0, 3),
            (2, 5, 9)
        );
    }

    #[test]
    fn capturing_group_with_alternation2() {
        assert_captures!(
            r"(abc)df(defg)|(123)",
            r"123abcdfdefg",
            (0, 0, 3),
            (3, 0, 3)
        );
    }

    #[test]
    fn capturing_group_with_alternation3() {
        assert_captures!(
            r"(abc)df(defg)|(1(23)a)",
            r"123abcdfdefg",
            (0, 0, 4),
            (3, 0, 4),
            (4, 1, 3)
        );
    }

    #[test]
    fn nested_capturing_group() {
        assert_captures!(
            r"(a(bc(de)))df(defg)",
            r"abcdedfdefgh",
            (0, 0, 11),
            (1, 0, 5),
            (2, 1, 5),
            (3, 3, 5),
            (4, 7, 11)
        );
    }

    #[test]
    fn empty_group() {
        assert_captures!(
            r"()af(())d(f()f)",
            r"afdffdiui",
            (0, 0, 5),
            (1, 0, 0),
            (2, 2, 2),
            (3, 2, 2),
            (4, 3, 5),
            (5, 4, 4)
        );
    }

    #[test]
    fn greedy_alternative() {
        // TODO: ripgrep looks for shortest match (aka short circuits on first accepting state)
        //       consider implementing this through a flag
        //       Relevant link: https://github.com/BurntSushi/ripgrep/discussions/1874
        assert_full_match!(r"abcf?|abcd", "abcd");
    }
}
