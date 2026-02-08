use crate::gex::features::{FlagMasks, FlagShifts, GexFeatures};
use std::collections::HashMap;

// NOTE: this actually forces us to use UTF-8
#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub enum Rule {
    Range(u32, u32, bool),
    Not(u32),
    IsWord(bool),
    IsDigit(bool),
    IsWhitespace(bool),
    Null,
}

#[derive(Debug, PartialEq, Eq, Copy, Clone)]
pub enum Next {
    Target(usize),
    Accept,
}

pub type Transition = (Rule, Next);

/// Extensible state struct.
/// Goal is to add ability to mark states as the beginning of a group etc, right now just a dumb
/// state machine state.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct State {
    pub transitions: Vec<Transition>,
    /// `true` indicates that a single falsy rule in the transitions should cause all other
    /// potential rules in this state to evaluate as falsy.
    pub flags: u64,
}

impl State {
    pub fn from_transitions(transitions: Vec<Transition>) -> Self {
        State {
            transitions,
            flags: 0x0,
        }
    }

    pub fn short_circuit_from_transitions(transitions: Vec<Transition>) -> Self {
        State {
            transitions,
            flags: FlagMasks::ShortCircuit as u64,
        }
    }

    // TODO: refactor acceptance so it is tracked in GexFeatures, not as a transition Next type
    pub fn accept_state() -> Self {
        State {
            transitions: vec![(Rule::Null, Next::Accept)],
            flags: 0x0,
        }
    }

    pub fn push(&mut self, transition: Transition) {
        self.transitions.push(transition)
    }

    pub fn short_circuit(&self) -> bool {
        (self.flags & FlagMasks::ShortCircuit as u64) != 0
    }

    pub fn group_number(&self) -> u16 {
        (self.flags >> FlagShifts::CapturingGroup as usize) as u16
    }

    pub fn close_group(&self) -> u8 {
        ((self.flags & FlagMasks::CloseGroup as u64) >> FlagShifts::CloseGroup as u64) as u8
    }
}

fn states_shifter(shift: usize) -> impl Fn(State) -> State {
    move |mut state: State| {
        for idx in 0..state.transitions.len() {
            let old_value = state.transitions[idx];
            state.transitions[idx] = if let (rule, Next::Target(next)) = old_value {
                (rule, Next::Target(next + shift))
            } else {
                old_value
            };
        }
        state
    }
}

/// A Non-deterministic Finite Automata for acceptance evaluation is represented here.
#[derive(Debug, PartialEq, Eq, Clone)]
pub struct GexMachine {
    /// Each state is a vector of unicode ranges and the state they map to
    pub states: Vec<State>,
    pub(super) features: GexFeatures,
    max_group_index: u16,
}

// TODO: implement find w/ explain -> might be hard with this implementation

/// NFA implementation for solving regex.
/// Supports operations to build composite machines via concatenation and alternation.
impl GexMachine {
    pub fn from_states(states: Vec<State>) -> Self {
        GexMachine {
            states,
            features: GexFeatures::new(),
            max_group_index: 0,
        }
    }

    /// Create NFA with the given states vec capacity.
    /// The consuming regex matcher should make a best-guess at the eventual size of the NFA to
    /// avoid excessive reallocation.
    pub fn with_capacity(cap: usize) -> Self {
        let mut states = Vec::with_capacity(cap);
        states.push(State::from_transitions(vec![(Rule::Null, Next::Target(1))]));
        states.push(State::accept_state());
        GexMachine::from_states(states)
    }

    pub fn default() -> Self {
        // TODO: when making a machine from a pattern, have a reasonable guess at the size of the
        // NFA
        GexMachine::with_capacity(1_000_000)
    }

    pub fn size(&self) -> usize {
        self.states.len()
    }

    // TODO: the problem is in here; the close group item is getting shifted to the incorrect
    // location (one state short)
    fn add_shifted_flags(
        &mut self,
        other_state_flags: HashMap<usize, Vec<u64>>,
        old_accept_idx: usize,
        maintain_root: bool,
    ) {
        let group_shift = self.max_group_index;
        for (state_idx, flags_vec) in other_state_flags.into_iter() {
            let new_idx = if maintain_root && state_idx == 0 {
                state_idx
            } else {
                state_idx + old_accept_idx
            };
            let mut shifted_flags = Some(
                flags_vec
                    .into_iter()
                    .filter(|flags| GexFeatures::group_number(*flags) != 0)
                    .map(|flags| GexFeatures::increment_group_number(flags, group_shift))
                    .collect::<Vec<u64>>(),
            );

            self.features
                .state_flags
                .entry(new_idx)
                .and_modify(|entry| entry.extend(shifted_flags.take().unwrap()))
                .or_insert_with(|| shifted_flags.take().unwrap());
        }
    }

    /// Concatenate the current NFA with another.
    /// The other NFA will be appended to the receiver.
    /// TODO: improve this so the current accept state doesn't become a null transition
    pub fn cons(mut self, other: GexMachine) -> GexMachine {
        let old_accept_idx = self.size() - 1;
        // IMPORTANT Assumption: the last state always contains a singular Accept
        self.states.pop();

        let new_states = other.states.into_iter().map(states_shifter(old_accept_idx));

        self.states.extend(new_states);

        self.add_shifted_flags(other.features.state_flags, old_accept_idx, false);

        self.max_group_index += other.max_group_index;

        self
    }

    // TODO: consider allowing arbitrary final states, not just a singular accept?

    /// Alternate the current NFA with another.
    /// The other NFA will be added as the "right hand side" entry of the alternation,
    /// and the receiver will be the "left hand side."
    /// TODO: determine if taking ownership of other is a good idea...
    pub fn or(mut self, other: GexMachine) -> GexMachine {
        self.states.reserve(other.size());

        let other_start = self.size();

        self.states[0].push((Rule::Null, Next::Target(other_start)));

        let new_accept_idx = self.size() + other.states.len();

        let old_accept = self
            .states
            .last_mut()
            .expect("A non-empty set of states is required")
            .transitions
            .last_mut()
            .expect("An Accept state is required");

        old_accept.1 = Next::Target(new_accept_idx);

        let new_states = other.states.into_iter().map(states_shifter(other_start));

        self.states.extend(new_states);

        self.add_shifted_flags(other.features.state_flags, other_start, false);

        self.max_group_index += other.max_group_index;

        // Maintain separate penultimate state for RHS, allows distinct flags to be maintained
        // NOTE: for future optimization, it might be possible to resolve this by instead shifting
        // the GroupOpen flags forward if they are on a null transition, then the close flags can
        // share a state and not collide
        self.states
            .last_mut()
            .unwrap()
            .transitions
            .last_mut()
            .unwrap()
            .1 = Next::Target(new_accept_idx);
        self.states.push(State::accept_state());

        self
    }

    // TODO: implement non-capturing groups
    pub fn group(mut self) -> Self {
        self.max_group_index += 1;
        let new_group_number = 1 << FlagShifts::CapturingGroup as u64;
        let last_idx = self.states.len() - 1;

        for flags_vec in self.features.state_flags.values_mut() {
            for flags in flags_vec.iter_mut() {
                *flags = GexFeatures::increment_group_number(*flags, 1);
            }
        }

        let start_flag = new_group_number;
        let end_flag = new_group_number | FlagMasks::CloseGroup as u64;

        self.features
            .state_flags
            .entry(0)
            .and_modify(|flags| {
                flags.push(start_flag);
            })
            .or_insert(vec![start_flag]);

        self.features
            .state_flags
            .entry(last_idx)
            .and_modify(|flags| {
                flags.push(end_flag);
            })
            .or_insert(vec![end_flag]);

        self
    }

    fn accept_zero(mut self) -> Self {
        let new_accept_idx = self.size();
        self.states[0].push((Rule::Null, Next::Target(new_accept_idx)));
        self
    }

    fn accept_repeats(mut self) -> Self {
        let new_accept_idx = self.size();
        self.states[new_accept_idx - 1].push((Rule::Null, Next::Target(0)));
        self
    }

    fn finalize_quantifier(mut self) -> Self {
        let new_accept_idx = self.size();
        for transition in self.states[new_accept_idx - 1].transitions.iter_mut() {
            if let (_, Next::Accept) = transition {
                transition.1 = Next::Target(new_accept_idx);
            }
        }
        self.states.push(State::accept_state());
        self
    }

    pub fn zero_or_more(self) -> Self {
        self.accept_zero().accept_repeats().finalize_quantifier()
    }

    pub fn one_or_more(self) -> Self {
        self.accept_repeats().finalize_quantifier()
    }

    pub fn zero_or_one(self) -> Self {
        self.accept_zero().finalize_quantifier()
    }

    pub fn repeat(self, lower: usize, op_upper: Option<usize>) -> Self {
        let mut repeat = self.clone();
        let at_least = self.repeat_exact(lower);
        repeat = match op_upper {
            Some(upper) => repeat.zero_or_one().repeat_exact(upper - lower),
            None => repeat.zero_or_more(),
        };
        at_least.cons(repeat)
    }

    pub fn repeat_exact(self, reps: usize) -> Self {
        let mut concat = self.clone();
        for _ in 0..reps - 1 {
            let new_self = self.clone();
            concat = concat.cons(new_self);
        }
        concat
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::gex::simple_machines::machine_for_character;
    use crate::matcher::Matcher;

    fn assert_match(gex_machine: &GexMachine, input: &str, match_string: &str) {
        let result = gex_machine.find(input);

        assert!(result.is_some());
        let result_match = result.unwrap();
        assert_eq!(match_string, &input[result_match.start..result_match.end]);
    }

    fn assert_full_match(gex_machine: &GexMachine, input: &str) {
        assert_match(gex_machine, input, input);
    }

    fn assert_no_match(gex_machine: &GexMachine, input: &str) {
        let result = gex_machine.find(input);

        assert!(result.is_none());
    }

    #[test]
    fn test_cons() {
        let gex_machine = machine_for_character('a')
            .cons(machine_for_character('b'))
            .cons(machine_for_character('c'));

        assert_full_match(&gex_machine, "abc");
        assert_no_match(&gex_machine, "cba");
    }

    #[test]
    fn test_or() {
        let gex_machine = machine_for_character('a').or(machine_for_character('b'));

        assert_full_match(&gex_machine, "a");
        assert_full_match(&gex_machine, "b");
        assert_match(&gex_machine, "aab", "a");
        assert_match(&gex_machine, "bab", "b");
        assert_match(&gex_machine, "babdef", "b");
        assert_no_match(&gex_machine, "c");
        assert_no_match(&gex_machine, "cdef");
    }

    #[test]
    fn test_zero_or_more() {
        let gex_machine = machine_for_character('a').zero_or_more();

        assert_full_match(&gex_machine, "a");
        assert_full_match(&gex_machine, "aa");
        assert_full_match(&gex_machine, "aaaaa");
        assert_full_match(&gex_machine, "");

        assert_match(&gex_machine, "aab", "aa");
        assert_match(&gex_machine, "baaaaa", "");
        assert_match(&gex_machine, "c", "");
    }

    #[test]
    fn test_zero_or_one() {
        let gex_machine = machine_for_character('a').zero_or_one();

        assert_full_match(&gex_machine, "a");
        assert_full_match(&gex_machine, "");

        assert_match(&gex_machine, "aa", "a");
        assert_match(&gex_machine, "aaaaa", "a");
        assert_match(&gex_machine, "aab", "a");
        assert_match(&gex_machine, "baaaaa", "");
        assert_match(&gex_machine, "c", "");
    }

    #[test]
    fn test_one_or_more() {
        let gex_machine = machine_for_character('a').one_or_more();

        assert_full_match(&gex_machine, "a");
        assert_full_match(&gex_machine, "aa");
        assert_full_match(&gex_machine, "aaaaa");
        assert_match(&gex_machine, "aab", "aa");
        assert_match(&gex_machine, "baaaaa", "aaaaa");
        assert_no_match(&gex_machine, "");
    }

    #[test]
    fn test_repetition() {
        let repeat_3 = machine_for_character('a').repeat_exact(3);

        assert_full_match(&repeat_3, "aaa");
        assert_no_match(&repeat_3, "aa");
        assert_match(&repeat_3, "aaaa", "aaa");

        let repeat_3_to_5 = machine_for_character('a').repeat(3, Some(5));
        println!("{:?}", repeat_3_to_5.find("aaaaaa"));
        assert_full_match(&repeat_3_to_5, "aaa");
        assert_full_match(&repeat_3_to_5, "aaaa");
        assert_full_match(&repeat_3_to_5, "aaaaa");
        assert_no_match(&repeat_3_to_5, "aa");
        assert_match(&repeat_3_to_5, "aaaaaa", "aaaaa");

        let repeat_3_onward = machine_for_character('a').repeat(3, None);
        assert_full_match(&repeat_3_onward, "aaa");
        assert_full_match(&repeat_3_onward, "aaaaa");
        assert_full_match(&repeat_3_onward, "aaaaaaaaaaaaaa");
        assert_no_match(&repeat_3_onward, "aa");
    }

    #[test]
    fn test_multiple_alternation() {
        let gex_machine = machine_for_character('a')
            .or(machine_for_character('b'))
            .or(machine_for_character('c'));

        assert_full_match(&gex_machine, "a");
        assert_full_match(&gex_machine, "b");
        assert_full_match(&gex_machine, "c");
        assert_no_match(&gex_machine, "d");
    }

    #[test]
    fn test_complex_composition() {
        // pattern: `(a|b)+ca?b*`
        let gex_machine = machine_for_character('a')
            .or(machine_for_character('b'))
            .one_or_more()
            .cons(machine_for_character('c'))
            .cons(machine_for_character('a').zero_or_one())
            .cons(machine_for_character('b').zero_or_more());

        assert_full_match(&gex_machine, "ac");
        assert_full_match(&gex_machine, "bc");
        assert_full_match(&gex_machine, "abbacabb");
        assert_full_match(&gex_machine, "bcbbbb");
        assert_full_match(&gex_machine, "baaaabcabbbb");
    }

    #[test]
    fn test_state_short_circuit() {
        let state = State::short_circuit_from_transitions(vec![]);

        assert!(state.short_circuit());
    }

    #[test]
    fn dfa() {
        // TODO: fix this test
        // TODO: this is motivation for changing acceptance from a state from a transition type
        let gex_machine = GexMachine::from_states(vec![
            State::from_transitions(vec![(
                Rule::Range('a' as u32, 'a' as u32, true),
                Next::Target(1),
            )]),
            State::from_transitions(vec![
                (Rule::Range('b' as u32, 'b' as u32, true), Next::Target(2)),
                (Rule::Range('c' as u32, 'c' as u32, true), Next::Target(3)),
                (Rule::Null, Next::Accept),
            ]),
            State::from_transitions(vec![
                (Rule::Range('b' as u32, 'b' as u32, true), Next::Target(2)),
                (Rule::Range('c' as u32, 'c' as u32, true), Next::Target(3)),
                (Rule::Null, Next::Accept),
            ]),
            State::from_transitions(vec![
                (Rule::Range('b' as u32, 'b' as u32, true), Next::Target(2)),
                (Rule::Range('c' as u32, 'c' as u32, true), Next::Target(3)),
                (Rule::Null, Next::Accept),
            ]),
        ]);

        assert_full_match(&gex_machine, "abccbbc");
    }

    #[test]
    fn null_transition_behavior() {
        // TODO: make sure a transition partway thru a chain of nulls is still respected if it is
        // the appropriate transition
        // example machine looks like: (matching (a|c))
        // -> 0 - eps -> 1 - eps -> 2 - eps -> 3
        //     \                     \
        //      c                     a
        //       \                     \
        //        4(a)                  5(a)
        let gex_machine = GexMachine::from_states(vec![
            State::from_transitions(vec![
                (Rule::Range('c' as u32, 'c' as u32, true), Next::Target(4)),
                (Rule::Null, Next::Target(1)),
            ]),
            State::from_transitions(vec![(Rule::Null, Next::Target(2))]),
            State::from_transitions(vec![
                (Rule::Range('a' as u32, 'a' as u32, true), Next::Target(2)),
                (Rule::Null, Next::Target(3)),
            ]),
            State::from_transitions(vec![(Rule::Null, Next::Target(3))]),
            State::from_transitions(vec![(Rule::Null, Next::Accept)]),
            State::from_transitions(vec![(Rule::Null, Next::Accept)]),
        ]);
        // TODO: this DOES NOT respect null behavior correctly
        assert_full_match(&gex_machine, "a");
        assert_full_match(&gex_machine, "c");
    }
}
