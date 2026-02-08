use crate::gex::{GexMachine, Next, Rule};
use std::collections::HashSet;

// TODO: implement Thompson's Construction
impl GexMachine {
    fn epsilon_closure(&self, state: usize) -> HashSet<usize> {
        let mut states = vec![state];
        let mut closure = HashSet::<usize>::new();

        while let Some(last_state_label) = states.pop() {
            if closure.contains(&last_state_label) {
                continue;
            }
            closure.insert(last_state_label);

            for (rule, transition) in self.states[last_state_label].transitions.iter() {
                if let Rule::Null = rule {
                    match transition {
                        Next::Target(next) => {
                            closure.insert(*next);
                            // This state might collapse further
                            states.push(*next);
                        }
                        Next::Accept => (),
                    }
                }
            }
        }

        closure
    }

    fn moves(states: Vec<usize>) {}

    fn to_dfa(&mut self) {
        ()
    }
}
