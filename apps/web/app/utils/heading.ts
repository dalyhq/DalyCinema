/** Размер крупного заголовка: у ранобэ названия бывают в сотню знаков, и целиком они важнее кегля */
export const headingSize = (title: string) => (title.length > 60 ? 'display--huge' : title.length > 28 ? 'display--long' : '')
