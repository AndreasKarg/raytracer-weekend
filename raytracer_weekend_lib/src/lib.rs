#![cfg_attr(not(feature = "std"), no_std)]

extern crate alloc;

mod aabb;
pub mod bvh;
pub mod camera;
pub mod hittable;
pub mod image_texture;
pub mod light_source;
pub mod material;
pub mod perlin;
mod ray;
pub mod texture;
pub mod vec3;

use alloc::boxed::Box;
use camera::Camera;
use core::fmt::Debug;
use derive_new::new;
use hittable::Hittable;
use itertools::iproduct;
use rand::{Rng, RngExt};
use ray::Ray;
#[cfg(feature = "serde")]
use serde::{Deserialize, Serialize};
use vec3::Color;
use eros::{bail, Result};
use ndarray::ArrayViewMut2;

const MAX_DEPTH: usize = 50;

#[derive(new)]
pub struct RenderPlanner {
    image_width: usize,
    image_height: usize,
}

impl RenderPlanner {
    pub fn tiles(&self, chunk_width: usize, chunk_height: usize) -> impl IntoIterator<Item = Tile> {
        let full_x_chunks = self.image_width / chunk_width;
        let remaining_width = self.image_width % chunk_width;

        let full_y_chunks = self.image_height / chunk_height;
        let remaining_height = self.image_height % chunk_height;

        let mut chunk_plans = Vec::new();

        let mut insert_row = |y0, y1| {
            for x_idx in 0..full_x_chunks {
                let x0 = x_idx * chunk_width;
                let x1 = x0 + chunk_width;

                chunk_plans.push(Tile { x0, x1, y0, y1 });
            }

            if remaining_width != 0 {
                let x0 = full_x_chunks * chunk_width;
                let x1 = x0 + remaining_width;

                chunk_plans.push(Tile { x0, x1, y0, y1 });
            }
        };

        for y_idx in 0..full_y_chunks {
            let y0 = y_idx * chunk_height;
            let y1 = y0 + chunk_height;

            insert_row(y0, y1);
        }

        if remaining_height != 0 {
            let y0 = full_y_chunks * chunk_height;
            let y1 = y0 + chunk_height;

            insert_row(y0, y1);
        }

        chunk_plans
    }
}

pub struct Tile {
    pub x0: usize,
    pub x1: usize,
    pub y0: usize,
    pub y1: usize,
}

impl Tile {
    pub fn render<R: Rng + ?Sized + 'static>(&self, mut out_buf: ArrayViewMut2<Pixel>, raytracer: &Raytracer<R>, rng: &mut R) -> Result<()> {
        let self_width = self.x1 - self.x0;
        let self_height = self.y1 - self.y0;

        let out_dimensions = out_buf.dim();
        if out_dimensions.0 < self_width as usize {
            bail!("Tile buffer not wide enough: Need {self_width}, got {}", out_dimensions.0);
        }

        if out_dimensions.1 < self_height as usize {
            bail!("Tile buffer not tall enough: Need {self_height}, got {}", out_dimensions.1);
        }

        for y in self.y0..self.y1 {
            for x in self.x0..self.x1 {
                let pixel = raytracer.sample_pixel(y as u32, x as u32, rng);
                out_buf[[y, x]] = pixel;
            }
        }

        Ok(())
    }
}

#[derive(new)]
pub struct Raytracer<'a, R: Rng + ?Sized> {
    world: &'a [Box<dyn Hittable<R>>],
    cam: &'a Camera,
    background: Color,
    image_width: usize,
    image_height: usize,
    samples_per_pixel: u32,
}

impl<'a, R: Rng + ?Sized + 'static> Raytracer<'a, R> {
    pub fn planner(&self) -> RenderPlanner {
        RenderPlanner::new(self.image_width, self.image_height)
    }

    // pub fn render(&'a self, rng: &'a mut R) -> impl Iterator<Item = Pixel> + 'a {
    //     let pixel_range = self.pixel_range();
    //     pixel_range
    //         .into_iter()
    //         .map(move |(j, i)| self.sample_pixel(j, i, rng))
    // }

    fn sample_pixel(&self, pixel_row: u32, pixel_column: u32, rng: &mut R) -> Pixel {
        let image_width = self.image_width;
        let image_height = self.image_height;

        let mut pixel_color = Color::new(0.0, 0.0, 0.0);
        for _ in 0..self.samples_per_pixel {
            let u = (pixel_column as f32 + rng.random::<f32>()) / ((image_width - 1) as f32);
            let v = (pixel_row as f32 + rng.random::<f32>()) / ((image_height - 1) as f32);
            let r = self.cam.get_ray(u, v, rng);
            pixel_color += self.sample_ray(&r, rng, MAX_DEPTH);
        }

        Pixel {
            row: pixel_row,
            column: pixel_column,
            color: pixel_color,
        }
    }

    fn sample_ray(&self, r: &Ray, rng: &mut R, depth: usize) -> Color {
        if depth == 0 {
            return Color::new(0.0, 0.0, 0.0);
        }

        let hit_record = match self.world.hit(r, 0.001, f32::INFINITY, rng) {
            Some(hit) => hit,
            _ => return self.background,
        };

        let emitted = hit_record
            .material
            .emitted(hit_record.texture_uv, &hit_record.p);

        let scatter = match hit_record.material.scatter(r, &hit_record, rng) {
            Some(scatter) => scatter,
            _ => return emitted,
        };

        emitted + scatter.attenuation * self.sample_ray(&scatter.scattered_ray, rng, depth - 1)
    }
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub struct Pixel {
    pub row: u32,
    pub column: u32,
    pub color: Color,
}

#[derive(Debug, Clone)]
#[cfg_attr(feature = "serde", derive(Serialize, Deserialize))]
pub enum ProgressMessage {
    ImageStart {
        width: u32,
        height: u32,
        samples_per_pixel: u32,
    },
    Pixel(Pixel),
    ImageEnd,
}
