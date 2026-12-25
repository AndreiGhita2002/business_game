use serde::{Deserialize, Serialize};
use sim::{Checksums, Command, MAX_COMMAND_BYTES, PlayerId, SAVE_VERSION, StampedCommand};

/// What the hash two machines compare before they play together starts from.
/// The data files' bytes are added to it.
pub const RULES_HASH_INPUT: (&str, u32) = (env!("CARGO_PKG_VERSION"), SAVE_VERSION);

/// What machines playing together say to each other. Only ever append.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Message {
    /// To the server, first of all. Refused unless the rules match.
    Hello {
        rules: u64,
        name: String,
    },
    /// Back: who you are, the game as it stands, and that the next turn is for
    /// the tick it is at.
    Welcome {
        player: PlayerId,
        game: Vec<u8>,
    },
    Refused {
        reason: String,
    },
    /// To the server, which decides when it runs. There is no player in it:
    /// the server knows whose connection it came over.
    Do {
        sequence: u32,
        command: Command,
    },
    /// To everyone: all that happens on one tick.
    Turn {
        tick: u64,
        commands: Vec<StampedCommand>,
    },
    /// To everyone, now and then: what the server's world came to after `tick`.
    Check {
        tick: u64,
        sums: Checksums,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ProtocolError {
    TooLong,
    Damaged,
}

pub fn write_message(message: &Message) -> Vec<u8> {
    postcard::to_allocvec(message).expect("a message can always be written")
}

/// Reads one message from bytes that could be anything. Clients only have
/// small things to say, so the server passes `from_client` to refuse long ones
/// before looking at them.
pub fn read_message(bytes: &[u8], from_client: bool) -> Result<Message, ProtocolError> {
    if from_client && bytes.len() > MAX_COMMAND_BYTES {
        return Err(ProtocolError::TooLong);
    }
    match postcard::take_from_bytes(bytes) {
        Ok((message, [])) => Ok(message),
        _ => Err(ProtocolError::Damaged),
    }
}
