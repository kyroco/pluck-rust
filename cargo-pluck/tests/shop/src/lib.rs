#![forbid(unsafe_code)]

pub mod cart {
    pub fn total(prices: &[u32]) -> u32 {
        prices.iter().map(|price| rounded(*price)).sum()
    }

    fn rounded(price: u32) -> u32 {
        price
    }

    #[cfg(test)]
    mod tests {
        use pluck_rust::checks;

        #[checks(super::rounded)]
        #[test]
        fn a_whole_price_stays() {
            assert_eq!(super::rounded(3), 3);
        }
    }
}

pub mod checkout {
    pub fn receipt(prices: &[u32]) -> String {
        format!("You paid {}", bank::take(crate::cart::total(prices), 0))
    }

    pub fn refund(paid: u32) -> u32 {
        paid
    }

    pub fn cancel() {}
}

pub struct Basket(pub Vec<u32>);

pub trait Weigh {
    fn weight(&self) -> u32;

    fn heavy(&self) -> bool {
        self.weight() > 10
    }
}

impl Basket {
    pub fn add(&mut self, price: u32) {
        self.0.push(price)
    }
}

impl Weigh for Basket {
    fn weight(&self) -> u32 {
        self.0.len() as u32
    }
}

pub fn dearest<T: Ord + Copy>(prices: &[T]) -> Option<T> {
    prices.iter().copied().max()
}
