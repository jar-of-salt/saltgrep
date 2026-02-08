use crate::gex::machine::{GexMachine, Next, Rule};
use crate::matcher::{Match, Matcher};
use std::collections::{HashMap, HashSet};
use std::iter::once;

#[derive(Debug, PartialEq, Eq, Clone)]
struct MatchCandidate {
    start: usize,
    end: Option<usize>,
}

impl MatchCandidate {
    fn new() -> Self {
        MatchCandidate::with_start(0)
    }

    fn with_start(start: usize) -> Self {
        MatchCandidate { start, end: None }
    }
}

impl Match {
    fn from_candidate(candidate: &MatchCandidate) -> Self {
        Match {
            start: candidate.start,
            end: candidate
                .end
                .expect("End required for conversion to a match"),
        }
    }
}

struct GexMatcher {
    /// Maps group index to a MatchCandidate, and, if applicable, the most recently completed match
    /// for that group index. Maintaining a copy of the most recent complete candidate allows for
    /// capturing groups repeated via quantifiers (+, *, etc.) to only be captured once, at their
    /// final encountered position.
    ///
    /// e.g. consider the following pattern:
    ///
    /// /ab(abc)*d/
    ///
    /// The match for Group 1 in the following search string would be:
    ///
    /// ababcabcd
    ///      ^^^
    ///      Group 1
    captures: Option<HashMap<u16, (MatchCandidate, Option<MatchCandidate>)>>,
}

impl GexMatcher {
    // TODO: optimize this; it gets called from a closue and repeatedly constructs the same
    // hashmap...
    fn unwrap_captures(&self) -> HashMap<u16, Match> {
        let mut actual_captures: HashMap<u16, Match> = HashMap::new();
        for (&idx, (candidate, previous_candidate)) in self.captures.as_ref().unwrap().iter() {
            if let Some(_) = candidate.end {
                actual_captures.insert(idx, Match::from_candidate(&candidate));
            } else if let Some(existing_candidate) = previous_candidate {
                actual_captures.insert(idx, Match::from_candidate(&existing_candidate));
            }
        }
        actual_captures
    }
}

/// Matcher-trait-specific impl for GexMachine
impl GexMachine {
    /// Evaluate whether a given input matches the given rule.
    ///
    /// Null transition rules will always evaluate as falsy since they need to be collapsed to next
    /// states without consuming a character, and this is handled separately.
    fn evaluate_rule(rule: &Rule, given: &char) -> bool {
        match rule {
            Rule::Range(start, end, positive) => {
                (*start <= *given as u32 && *given as u32 <= *end) ^ !positive
            }
            Rule::Not(value) => *given as u32 != *value,
            Rule::IsWord(positive) => given.is_alphanumeric() ^ !positive,
            Rule::IsDigit(positive) => given.is_numeric() ^ !positive,
            Rule::IsWhitespace(positive) => given.is_whitespace() ^ !positive,
            Rule::Null => false, // skip Null bc it will collapse from the previous state
        }
    }

    /// Follows Null (Epsilon) transitions until the current states are all non-Null transitions.
    ///
    /// Prevents consumption of input on Null transitions.
    fn collapse_null_transitions(
        &self,
        curr_states: HashSet<usize>,
        position: usize,
        matcher: &mut GexMatcher,
    ) -> (HashSet<usize>, bool) {
        // Keep track of visited states to prevent uncontrolled recursive collapse.
        let mut visited = HashSet::<usize>::new();
        let mut collapsed_states = HashSet::<usize>::new();
        let mut states = curr_states.into_iter().collect::<Vec<usize>>();

        let mut accept = false;

        while let Some(last_state_label) = states.pop() {
            collapsed_states.insert(last_state_label);
            if visited.contains(&last_state_label) {
                continue;
            }
            visited.insert(last_state_label);

            if let Some(state) = self.states.get(last_state_label) {
                self.evaluate_state_flags(matcher, last_state_label, position);
                for (rule, transition) in state.transitions.iter() {
                    if let Rule::Null = rule {
                        match transition {
                            Next::Target(next) => {
                                collapsed_states.insert(*next);
                                // This state might collapse further
                                states.push(*next);
                            }
                            Next::Accept => accept = true,
                        }
                        // TODO: verify this behaves correctly and doesn't ignore transitions on
                        // intervening null transitions, as noted in a future test of machine.rs
                        collapsed_states.remove(&last_state_label);
                    }
                }
            }
        }
        (collapsed_states, accept)
    }

    fn capture_group(&self, matcher: &mut GexMatcher, state_label: usize, position: usize) {
        if let Some(group_numbers) = self.features.group_numbers(state_label) {
            for (group_number, close_group_flag) in group_numbers {
                let captures = matcher.captures.as_mut().unwrap();
                let prev_capture = captures
                    .get(&group_number)
                    .map(|(_, prev)| prev)
                    .cloned()
                    .flatten();
                match close_group_flag {
                    // Guarantee that we will match the LAST instance of a capturing group
                    0 => {
                        captures.insert(
                            group_number,
                            (MatchCandidate::with_start(position), prev_capture),
                        );
                    }
                    1 => {
                        let mut got_capture = captures.get_mut(&group_number);
                        let curr_capture = got_capture
                            .as_mut()
                            .expect("No corresponding open for capturing group");
                        curr_capture.0.end = Some(position);
                        curr_capture.1 = Some(curr_capture.0.clone());
                    }
                    _ => panic!("unrecognized group flag"),
                }
            }
        }
    }

    fn evaluate_state_flags(&self, matcher: &mut GexMatcher, state_label: usize, position: usize) {
        if matcher.captures.is_some() {
            self.capture_group(matcher, state_label, position);
        }
    }

    /// Attempts to consume an input and determines the set of states after the transition.
    fn do_transition(
        &self,
        curr_states: &HashSet<usize>,
        input_char: &char,
        matcher: &mut GexMatcher,
        position: usize,
    ) -> (HashSet<usize>, bool, usize) {
        let mut new_states: HashSet<usize> = HashSet::new();

        let mut consumed_a_character = false;
        let mut new_position = position;
        let mut accepted = false;

        for state_label in curr_states.iter() {
            if let Some(state) = self.states.get(*state_label) {
                let mut short_circuit = false;
                let mut states_to_add: HashSet<usize> = HashSet::new();

                self.evaluate_state_flags(matcher, *state_label, position);
                for (rule, transition) in state.transitions.iter() {
                    if GexMachine::evaluate_rule(rule, input_char) {
                        consumed_a_character = true;
                        match transition {
                            Next::Target(next) => {
                                states_to_add.insert(*next);
                            }
                            Next::Accept => {
                                accepted = true;
                            }
                        }
                    } else if state.short_circuit() {
                        consumed_a_character = false;
                        short_circuit = true;
                        break;
                    }
                }

                if short_circuit {
                    break;
                }
                new_states.extend(states_to_add);
            }
        }

        if consumed_a_character {
            new_position += input_char.len_utf8();
        }

        // handle Null states, as they should not consume a character
        let (new_states, accepted_via_null) =
            self.collapse_null_transitions(new_states, new_position, matcher);

        (new_states, accepted || accepted_via_null, new_position)
    }

    fn run_machine(&self, input: &str, matcher: &mut GexMatcher) -> Option<Match> {
        // start state is always the zeroth state
        let mut curr_states = HashSet::from([0]);
        let start_position = 0;
        let mut position = start_position;
        let mut next_position: usize;
        let accepted_via_null: bool;
        let mut accepted: bool;

        let mut candidate = MatchCandidate::new();
        candidate.start = start_position;

        (curr_states, accepted_via_null) =
            self.collapse_null_transitions(curr_states, position, matcher);

        if accepted_via_null {
            candidate.end = Some(start_position);
        }

        for input_char in input[start_position..].chars() {
            (curr_states, accepted, next_position) =
                self.do_transition(&curr_states, &input_char, matcher, position);

            if next_position > position {
                position = next_position;
                if accepted {
                    candidate.end = Some(position);
                }
            }

            if curr_states.len() == 0 {
                break;
            }
        }

        if candidate.end.is_some() {
            Some(Match::from_candidate(&candidate))
        } else {
            None
        }
    }

    fn find_first_match<T>(
        &self,
        matcher: &mut GexMatcher,
        input: &str,
        extract_match: impl Fn(Match, &mut GexMatcher) -> T,
        apply_correction: impl Fn((usize, T)) -> T,
    ) -> Option<T> {
        // Allow for the case of an empty string match before iterating through remaining chars
        once((0, '\0'))
            .chain(input.char_indices())
            .map(|(idx, _)| {
                self.run_machine(&input[idx..], matcher)
                    .map(|found| (idx, extract_match(found, matcher)))
            })
            .find(Option::is_some)
            .flatten()
            .map(apply_correction)
    }
}

impl Matcher for GexMachine {
    fn find_at(&self, input: &str, at: usize) -> Option<Match> {
        let mut matcher = GexMatcher { captures: None };
        let start_input = &input[at..];

        let on_found = |found, _: &mut GexMatcher| found;
        let correction = |(offset, found): (usize, Match)| found.shift(offset + at);

        self.find_first_match(&mut matcher, start_input, on_found, correction)

        // TODO: test this at a different location than the start of the string w/ a zero or more
    }

    fn captures_at(&self, input: &str, at: usize) -> Option<HashMap<u16, Match>> {
        let mut matcher = GexMatcher {
            captures: Some(HashMap::new()),
        };
        let start_input = &input[at..];

        let on_found = |found, matcher: &mut GexMatcher| {
            let mut captures = matcher.unwrap_captures();
            captures.insert(0, found);
            captures
        };

        let correction = |(offset, mut captures): (usize, HashMap<u16, Match>)| {
            for (_, capture) in captures.iter_mut() {
                *capture = capture.shift(offset + at);
            }
            captures
        };

        self.find_first_match(&mut matcher, start_input, on_found, correction)
    }
}
