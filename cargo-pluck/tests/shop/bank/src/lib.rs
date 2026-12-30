pub fn open(balance: u32) -> u32 {
    balance
}

pub fn take(balance: u32, amount: u32) -> u32 {
    balance.saturating_sub(amount)
}

#[cfg(test)]
mod tests {
    #[test]
    fn takes_no_more_than_there_is() {
        assert_eq!(super::take(1, 2), 0);
    }
}
